//! Apple Home and other Matter apps, over Wi-Fi.
//!
//! Bluetooth is only used to pair. Everything that could move the lock goes
//! through [`crate::components::lock`], like the button does.

mod door_lock;

use alloc::vec;
use alloc::vec::Vec;
use core::pin::pin;

use defmt::{error, info, warn};
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_futures::select::{Either, Either3, select3};
use embassy_time::{Duration, Timer};
use esp_bootloader_esp_idf::partitions::{
    DataPartitionSubType, Error as PartitionError, PARTITION_TABLE_MAX_LEN, PartitionType,
    read_partition_table,
};
use esp_hal::Blocking;
use esp_hal::flash::Flash;
use esp_hal::peripherals::{ADC1, BT, FLASH, RNG, WIFI};
use esp_hal::rng::{Trng, TrngSource};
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
use rs_matter_embassy::wireless::esp::EspWifiRadio;
use rs_matter_embassy::wireless::{EmbassyWifi, EmbassyWifiNetwork};
use smart_lock_core::setup_code::{self, SetupCode, SetupCodeOrigin, SetupCodeStore};
use static_cell::{ConstStaticCell, StaticCell};

use crate::components::button::BUTTON_RESET_SIGNAL;
use crate::components::{ComponentRegistry, lock};
use door_lock::DoorLockHandler;

/// Memory for the futures `rs-matter-stack` creates while running. Same as in
/// the Matter light test.
const BUMP_SIZE: usize = 22_000 + BTP_BUMP_SIZE;

/// Endpoint 0 holds Matter's own clusters, so the lock is endpoint 1.
const LOCK_ENDPOINT_ID: u16 = 1;

/// Where the setup code is saved. A button reset leaves it alone.
const SETUP_CODE_KEY: u16 = VENDOR_KEYS_START + 1;

/// Wait before restarting after Matter stopped with an error.
const RESTART_DELAY: Duration = Duration::from_secs(10);

/// How often free memory is logged.
const MEMORY_LOG_INTERVAL: Duration = Duration::from_secs(10);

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

/// The chip parts that Matter needs.
pub struct MatterPeripherals {
    /// Wi-Fi radio.
    pub wifi: WIFI<'static>,
    /// Bluetooth radio, for pairing.
    pub bt: BT<'static>,
    /// Flash, for pairings and the setup code.
    pub flash: FLASH<'static>,
    /// Random number generator.
    pub rng: RNG<'static>,
    /// Converter whose noise feeds the random number generator.
    pub adc1: ADC1<'static>,
}

/// Run Matter until the button reset or an error, then restart the chip.
///
/// The button and the servo have their own tasks and don't depend on this. If
/// Matter can't start, this waits instead of restarting, so they keep working.
#[allow(
    clippy::large_stack_frames,
    reason = "sets up the whole stack once, on the main task"
)]
pub async fn run(registry: &'static ComponentRegistry, peripherals: MatterPeripherals) -> ! {
    // The true random source must stay alive while the crypto provider uses it.
    let _trng_source = TrngSource::new(peripherals.rng, peripherals.adc1);
    let trng = Trng::try_new().expect("random source is running");

    let mut flash = match Flash::new(peripherals.flash, Default::default()) {
        Ok(flash) => flash,
        Err(error) => without_matter(&error).await,
    };
    let mut store = match open_store(&mut flash) {
        Ok(store) => store,
        Err(error) => without_matter(&error).await,
    };
    let setup_code = match load_or_create_setup_code(&mut store, &trng) {
        Ok(code) => code,
        Err(error) => {
            drop(store);
            unreadable_storage(&mut flash, &error).await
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

    let outcome = if let Err(error) = started {
        error!(
            "Matter can't read its saved homes. Hold the button for 10 s to erase them: {}",
            defmt::Debug2Format(&error)
        );
        BUTTON_RESET_SIGNAL.wait().await;
        Either::Second(())
    } else {
        let kv = stack.matter().kv(&mut store);
        let mut matter = pin!(stack.run_wifi(
            EmbassyWifi::new(
                EspWifiRadio::new(peripherals.wifi, peripherals.bt),
                POOL.take(),
                weak_rand,
                true, // Use a random Bluetooth address
                stack,
            ),
            &crypto,
            (NODE, &handler),
            &kv,
            (),
        ));
        match select3(&mut matter, BUTTON_RESET_SIGNAL.wait(), log_free_memory()).await {
            Either3::First(result) => Either::First(result),
            Either3::Second(()) => Either::Second(()),
            Either3::Third(never) => never,
        }
    };

    match outcome {
        Either::First(result) => {
            error!("Matter stopped: {}", defmt::Debug2Format(&result));
            Timer::after(RESTART_DELAY).await;
        }
        Either::Second(()) => {
            warn!("Button reset: forgetting all homes");
            lock::begin_reset();
            if let Err(error) = stack.reset(&crypto, (NODE, &handler), store).await {
                error!("Reset failed: {}", defmt::Debug2Format(&error));
            }
        }
    }
    restart().await
}

/// Report why Matter can't run, and leave the button and servo to their tasks.
async fn without_matter(error: &impl core::fmt::Debug) -> ! {
    error!(
        "Matter can't start. Only the button works: {}",
        defmt::Debug2Format(error)
    );
    core::future::pending().await
}

/// Leave the button and servo to their tasks until the button is held for 10 s.
/// Then erase all of Matter's storage and restart.
///
/// The setup code goes too, because it can't be read. Without this, nothing the
/// owner can do at the lock would bring Matter back.
async fn unreadable_storage(
    flash: &mut Flash<'static, Blocking>,
    error: &impl core::fmt::Debug,
) -> ! {
    error!(
        "Matter can't read its storage. Hold the button for 10 s to erase it. The lock then gets a new setup code: {}",
        defmt::Debug2Format(error)
    );
    BUTTON_RESET_SIGNAL.wait().await;
    warn!("Button reset: erasing Matter's storage");
    lock::begin_reset();
    if let Err(error) = erase_store(flash) {
        error!("Erase failed: {}", defmt::Debug2Format(&error));
    }
    restart().await
}

/// Restart the chip, once a movement that is under way has finished.
async fn restart() -> ! {
    while lock::is_moving() {
        Timer::after_millis(20).await;
    }
    warn!("Restarting");
    esp_hal::system::software_reset()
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

/// Opens Matter's storage in the flash partition set aside for settings (NVS).
fn open_store<'a>(
    flash: &'a mut Flash<'static, Blocking>,
) -> Result<impl KvBlobStore + 'a, PartitionError> {
    let mut buf = [0u8; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(flash, &mut buf)?;
    let nvs = table
        .find_partition(PartitionType::Data(DataPartitionSubType::Nvs))?
        .ok_or(PartitionError::Invalid)?;
    let len = nvs.len();
    let region = nvs.as_flash_region(flash)?;
    Ok(SeqMapKvBlobStore::new(BlockingAsync::new(region), 0..len))
}

/// Erases Matter's storage, including the setup code.
fn erase_store(flash: &mut Flash<'static, Blocking>) -> Result<(), PartitionError> {
    let mut buf = [0u8; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(flash, &mut buf)?;
    let nvs = table
        .find_partition(PartitionType::Data(DataPartitionSubType::Nvs))?
        .ok_or(PartitionError::Invalid)?;
    let len = nvs.len();
    nvs.as_flash_region(flash)?.erase(0, len)
}

/// Logs free heap and never-used main stack. Never returns.
async fn log_free_memory() -> ! {
    let mut lowest = usize::MAX;
    loop {
        for _ in 0..MEMORY_LOG_INTERVAL.as_millis() / 100 {
            lowest = lowest.min(esp_alloc::HEAP.free());
            Timer::after_millis(100).await;
        }
        let (stack_size, stack_unused) = crate::stack_usage::usage();
        info!(
            "MEMORY: heap free {} now, {} at the lowest; main stack never used {} of {}",
            esp_alloc::HEAP.free(),
            lowest,
            stack_unused,
            stack_size
        );
    }
}
