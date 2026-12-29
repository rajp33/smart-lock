//! Apple Home and other Matter apps, over Wi-Fi.
//!
//! Matter uses Bluetooth only to pair. Everything that could move the lock goes
//! through [`crate::components::lock`], like the button does.

mod door_lock;
mod turns;

use alloc::vec;
use alloc::vec::Vec;
use core::pin::pin;

use defmt::{error, info, warn};
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Timer};
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use esp_hal::peripherals::WIFI;
use esp_hal::rng::Trng;
use esp_radio::wifi::{ControllerConfig, Interface};
use rs_matter_embassy::ble::{TroubleBtpGattService, TroubleBtpGattServiceContext};
use rs_matter_embassy::enet::EnetLegacyDriver;
use rs_matter_embassy::enet::net::StaticPool;
use rs_matter_embassy::matter::crypto::{Crypto, default_crypto};
use rs_matter_embassy::matter::dm::clusters::basic_info::BasicInfoConfig;
use rs_matter_embassy::matter::dm::clusters::decl::door_lock::ClusterHandler as _;
use rs_matter_embassy::matter::dm::clusters::desc::{self, ClusterHandler as _};
use rs_matter_embassy::matter::dm::clusters::identify::{ClusterHandler as _, IdentifyHandler};
use rs_matter_embassy::matter::dm::devices::DEV_TYPE_DOOR_LOCK;
use rs_matter_embassy::matter::dm::devices::test::{DAC_PRIVKEY, TEST_DEV_ATT, TEST_DEV_DET};
use rs_matter_embassy::matter::dm::endpoints::ROOT_ENDPOINT_ID;
use rs_matter_embassy::matter::dm::{Async, Dataver, EmptyHandler, Endpoint, Node};
use rs_matter_embassy::matter::pairing::{BasicCommData, DevCommData};
use rs_matter_embassy::matter::persist::{
    KV_BUF_SIZE, KvBlobStore, PersistError, VENDOR_KEYS_START,
};
use rs_matter_embassy::matter::utils::init::InitMaybeUninit;
use rs_matter_embassy::matter::{clusters, devices};
use rs_matter_embassy::persist::SeqMapKvBlobStore;
use rs_matter_embassy::rand::reseeding_csprng;
use rs_matter_embassy::stack::MatterStack;
use rs_matter_embassy::stack::wireless::BTP_BUMP_SIZE;
use rs_matter_embassy::wifi::esp::EspWifiController;
use rs_matter_embassy::wireless::esp::create_wifi_controller;
use rs_matter_embassy::wireless::{
    EmbassyWifi, EmbassyWifiNetwork, PreexistingGatt, PreexistingWifiRadio,
};
use smart_lock_core::setup_code::{self, SetupCode, SetupCodeOrigin, SetupCodeStore};
use static_cell::{ConstStaticCell, StaticCell};
use trouble_host::prelude::{Controller, DefaultPacketPool, Stack};

use crate::components::{ComponentRegistry, lock};
use crate::flash::{self, SharedFlash};
use crate::phones::{Air, Phones};
use crate::radio::reset_requested;
use door_lock::DoorLockHandler;
use turns::TakingTurns;

/// Memory for the futures `rs-matter-stack` creates while running. Same as in
/// the Matter light test.
const BUMP_SIZE: usize = 22_000 + BTP_BUMP_SIZE;

/// Endpoint 0 holds Matter's own clusters, so the lock is endpoint 1.
const LOCK_ENDPOINT_ID: u16 = 1;

/// Where the setup code is saved. A button reset leaves it alone.
const SETUP_CODE_KEY: u16 = VENDOR_KEYS_START + 1;

/// Wait before restarting after Matter stopped with an error.
const RESTART_DELAY: Duration = Duration::from_secs(10);

const PRODUCT_NAME: &str = if lock::BENCH_BUILD {
    "Bench lock"
} else {
    "Smart Lock"
};

/// How the lock introduces itself. It isn't certified, so it uses the vendor
/// and product numbers that Matter sets aside for tests.
const DEVICE: BasicInfoConfig = BasicInfoConfig {
    vendor_name: "Smart Lock",
    product_name: PRODUCT_NAME,
    device_name: PRODUCT_NAME,
    device_type: Some(DEV_TYPE_DOOR_LOCK.dtype),
    serial_no: "1",
    ..TEST_DEV_DET
};

const NODE: Node = Node {
    endpoints: &[
        MatterStack::<0, EmbassyWifiNetwork>::wifi_root_endpoint(),
        Endpoint::new(
            LOCK_ENDPOINT_ID,
            devices!(DEV_TYPE_DOOR_LOCK),
            clusters!(
                desc::DescHandler::CLUSTER,
                IdentifyHandler::<()>::CLUSTER,
                DoorLockHandler::CLUSTER
            ),
        ),
    ],
};

/// Packet buffers of the network stack.
static POOL: ConstStaticCell<StaticPool> = ConstStaticCell::new(StaticPool::new());

/// The Matter stack is too large for the program stack, so it lives here.
static STACK: StaticCell<MatterStack<BUMP_SIZE, EmbassyWifiNetwork>> = StaticCell::new();

/// The state of Matter's Bluetooth pairing service.
static PAIRING: ConstStaticCell<TroubleBtpGattServiceContext> =
    ConstStaticCell::new(TroubleBtpGattServiceContext::new());

/// Run Matter over Wi-Fi, with pairing over the Bluetooth stack that the phones
/// use too.
///
/// Returns when the lock must restart: after the button reset, which also
/// forgets the phones, or some time after an error. If Matter can't start, this
/// only waits for the button reset, so that everything else keeps working.
#[allow(
    clippy::large_stack_frames,
    reason = "sets up the whole stack once, on the main task"
)]
pub async fn run<C: Controller>(
    registry: &'static ComponentRegistry,
    wifi: WIFI<'static>,
    flash: SharedFlash,
    ble: &Stack<'_, C, DefaultPacketPool>,
    air: &Air,
    phones: Option<&Phones>,
) {
    let trng = Trng::try_new().expect("random source is running");
    let Some(mut store) = open_store(flash) else {
        return reset_requested(phones).await;
    };
    let setup_code = match load_or_create_setup_code(&mut store, &trng) {
        Ok(code) => code,
        Err(error) => {
            drop(store);
            return unreadable_storage(flash, phones, &error).await;
        }
    };

    let stack = STACK.uninit().init_with(MatterStack::init(
        &DEVICE,
        DevCommData::Passcode(BasicCommData {
            password: setup_code.passcode().to_le_bytes().into(),
            discriminator: setup_code.discriminator(),
        }),
        &TEST_DEV_ATT,
    ));

    let crypto = default_crypto(
        reseeding_csprng(trng, 1000).expect("random generator starts"),
        DAC_PRIVKEY,
    );
    let mut weak_rand = crypto.weak_rand().expect("random generator starts");

    let handler = EmptyHandler
        .chain(
            |e, _| e == ROOT_ENDPOINT_ID,
            Async(MatterStack::<0, EmbassyWifiNetwork>::root_handler(
                stack.matter(),
                &(),
                &mut weak_rand,
            )),
        )
        .chain(
            |e, c| e == LOCK_ENDPOINT_ID && c == DoorLockHandler::CLUSTER.id,
            Async(
                DoorLockHandler::new(
                    Dataver::new_rand(&mut weak_rand),
                    LOCK_ENDPOINT_ID,
                    stack.matter(),
                    registry,
                )
                .adapt(),
            ),
        )
        .chain(
            |e, c| e == LOCK_ENDPOINT_ID && c == IdentifyHandler::<()>::CLUSTER.id,
            Async(IdentifyHandler::new(Dataver::new_rand(&mut weak_rand)).adapt()),
        )
        .chain(
            |e, c| e == LOCK_ENDPOINT_ID && c == desc::DescHandler::CLUSTER.id,
            Async(desc::DescHandler::new(Dataver::new_rand(&mut weak_rand)).adapt()),
        );

    // Opens pairing, and prints the setup code, only while no home is paired.
    let started = stack.startup(&crypto, &mut store).await;

    if let Err(error) = started {
        error!(
            "Matter can't read its saved homes. Hold the button for 10 s to erase them: {}",
            defmt::Debug2Format(&error)
        );
        reset_requested(phones).await;
    } else {
        let wifi = match create_wifi_controller(wifi, ControllerConfig::default(), true) {
            Ok(wifi) => wifi,
            Err(error) => {
                error!("Wi-Fi can't start: {}", defmt::Debug2Format(&error));
                return Timer::after(RESTART_DELAY).await;
            }
        };
        let pairing = TakingTurns::new(
            TroubleBtpGattService::new(ble.peripheral(), PAIRING.take()),
            air,
            || ble.connections().count() > phones.map_or(0, Phones::connected),
        );
        let kv = stack.matter().kv(&mut store);
        let mut matter = pin!(stack.run_wifi(
            EmbassyWifi::new(
                PreexistingWifiRadio::new(
                    EnetLegacyDriver::new(Interface::station()),
                    EspWifiController::new(wifi),
                    PreexistingGatt(pairing),
                ),
                POOL.take(),
                weak_rand,
                false, // Unused: the caller has made the Bluetooth stack
                stack,
            ),
            &crypto,
            (NODE, &handler),
            &kv,
            (),
        ));
        if let Either::First(result) = select(&mut matter, reset_requested(phones)).await {
            error!("Matter stopped: {}", defmt::Debug2Format(&result));
            return Timer::after(RESTART_DELAY).await;
        }
    }

    warn!("Forgetting all homes");
    if let Err(error) = stack.reset(&crypto, (NODE, &handler), store).await {
        error!("Reset failed: {}", defmt::Debug2Format(&error));
    }
}

/// Leave everything else running until the button is held for 10 s. Then erase
/// all of Matter's storage, and return so that the lock restarts.
///
/// The setup code goes too, because it can't be read. Without this, nothing the
/// owner can do at the lock would bring Matter back.
async fn unreadable_storage(
    flash: SharedFlash,
    phones: Option<&Phones>,
    error: &impl core::fmt::Debug,
) {
    error!(
        "Matter can't read its storage. Hold the button for 10 s to erase it. The lock then gets a new Apple Home code: {}",
        defmt::Debug2Format(error)
    );
    reset_requested(phones).await;
    warn!("Erasing Matter's storage");
    let erased = flash.partition(flash::MATTER).map(|mut partition| {
        let len = partition.capacity() as u32;
        partition.erase(0, len)
    });
    if !matches!(erased, Some(Ok(()))) {
        error!("Erase failed: {}", defmt::Debug2Format(&erased));
    }
}

/// Keeps the setup code in Matter's storage.
struct CodeStore<'a, S> {
    store: &'a mut S,
    // Finding one saved item means reading past all the others, so this has to hold
    // the largest of them: once a home is paired, its certificates.
    buf: Vec<u8>,
}

impl<S: KvBlobStore> SetupCodeStore for CodeStore<'_, S> {
    type Error = PersistError;

    fn load(&mut self) -> Result<Option<&[u8]>, PersistError> {
        self.store.load(SETUP_CODE_KEY, &mut self.buf)
    }

    fn save(&mut self, bytes: &[u8; SetupCode::LEN]) -> Result<(), PersistError> {
        self.store.store(SETUP_CODE_KEY, bytes, &mut self.buf)
    }
}

/// Read the saved setup code, or make one on the first start.
fn load_or_create_setup_code(
    store: &mut impl KvBlobStore,
    trng: &Trng,
) -> Result<SetupCode, PersistError> {
    let mut store = CodeStore {
        store,
        buf: vec![0; KV_BUF_SIZE],
    };
    let (code, origin) = setup_code::load_or_create(&mut store, || {
        let mut random = [0; SetupCode::LEN];
        trng.read(&mut random);
        random
    })?;
    match origin {
        SetupCodeOrigin::Saved => {}
        SetupCodeOrigin::New => info!("Made a new setup code for this lock"),
        SetupCodeOrigin::ReplacedDamaged => {
            warn!("The saved setup code was damaged. The code on the label no longer works.");
        }
    }
    Ok(code)
}

/// Opens Matter's storage in the flash partition set aside for settings.
fn open_store(flash: SharedFlash) -> Option<impl KvBlobStore> {
    let partition = flash.partition(flash::MATTER)?;
    let len = partition.capacity() as u32;
    Some(SeqMapKvBlobStore::new(
        BlockingAsync::new(partition),
        0..len,
    ))
}
