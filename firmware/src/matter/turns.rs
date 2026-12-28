//! Lets Matter pairing and the phones share the one advertisement.

use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Timer};
use rs_matter_embassy::matter::error::Error;
use rs_matter_embassy::matter::stack::ble::GattPeripheral;
use rs_matter_embassy::matter::transport::network::btp::{AdvData, Btp};

use crate::phones::Air;

/// Time between two looks at Matter's connection.
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// Matter's pairing service, taking turns with the phones until a home app
/// connects.
pub struct TakingTurns<'a, G, F> {
    service: G,
    air: &'a Air,
    /// Whether a home app is connected to the service.
    in_use: F,
}

impl<'a, G, F: Fn() -> bool> TakingTurns<'a, G, F> {
    /// Wrap Matter's service.
    pub const fn new(service: G, air: &'a Air, in_use: F) -> Self {
        Self {
            service,
            air,
            in_use,
        }
    }
}

impl<G: GattPeripheral, F: Fn() -> bool> GattPeripheral for TakingTurns<'_, G, F> {
    async fn run(
        &mut self,
        btp: &Btp,
        service_name: &str,
        adv_data: &AdvData,
    ) -> Result<(), Error> {
        loop {
            let turn = self.air.matter_turn().await;
            let over = async {
                self.air.slice().await;
                // Stopping the service would cut off a pairing. Look twice, in
                // case a phone is just leaving.
                while (self.in_use)() || {
                    Timer::after(LOOK_AGAIN).await;
                    (self.in_use)()
                } {
                    Timer::after(LOOK_AGAIN).await;
                }
            };
            if let Either::First(ended) =
                select(self.service.run(btp, service_name, adv_data), over).await
            {
                return ended;
            }
            drop(turn);
            self.air.matter_pause().await;
        }
    }
}
