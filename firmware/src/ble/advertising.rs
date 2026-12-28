use bleps::{
    ad_structure::{
        AdStructure, BR_EDR_NOT_SUPPORTED, LE_GENERAL_DISCOVERABLE, create_advertising_data,
    },
    asynch::Ble,
    att::Uuid,
};
use heapless::String;

const SERVICE_UUID_LE: [u8; 16] = [
    0xbc, 0x9a, 0x78, 0x56, 0x34, 0x12, 0x34, 0x12, 0x34, 0x12, 0x34, 0x12, 0x78, 0x56, 0x34, 0x12,
];

/// Build the stable advertised name from the final two MAC octets.
pub fn device_name(mac: [u8; 6]) -> String<14> {
    use core::fmt::Write;
    let mut name = String::new();
    write!(name, "SmartLock-{:02X}{:02X}", mac[4], mac[5]).unwrap();
    name
}

/// Configure connectable advertising and a name-bearing scan response.
pub async fn start<T>(ble: &mut Ble<T>, name: &str) -> Result<(), bleps::Error>
where
    T: embedded_io_async::Read + embedded_io_async::Write,
{
    let uuid = Uuid::Uuid128(SERVICE_UUID_LE);
    ble.cmd_set_le_advertising_parameters().await?;
    ble.cmd_set_le_advertising_data(
        create_advertising_data(&[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::ServiceUuids128(core::slice::from_ref(&uuid)),
        ])
        .map_err(|_| bleps::Error::Failed(0xff))?,
    )
    .await?;
    ble.cmd_set_le_scan_rsp_data(
        create_advertising_data(&[AdStructure::CompleteLocalName(name)])
            .map_err(|_| bleps::Error::Failed(0xff))?,
    )
    .await?;
    ble.cmd_set_le_advertise_enable(true).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mac_suffix_is_uppercase_and_fixed_width() {
        assert_eq!(
            device_name([0, 1, 2, 3, 0x0a, 0xbc]).as_str(),
            "SmartLock-0ABC"
        );
    }
}
