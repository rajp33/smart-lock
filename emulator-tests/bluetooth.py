"""The Bluetooth air between the emulated lock and the home app.

Two virtual Bluetooth controllers in one process, each served on a TCP port.
The emulator connects to the first and the home app (`home/home.mjs`) to the
second. No Bluetooth hardware or kernel support is involved.
"""

import argparse
import asyncio

from bumble import hci
from bumble.controller import Controller
from bumble.link import LocalLink
from bumble.transport import open_transport


class FixedAddressController(Controller):
    """Keeps its address, because the link delivers packets by address."""

    def on_hci_le_set_random_address_command(self, command):
        return hci.HCI_StatusReturnParameters(hci.HCI_ErrorCode.SUCCESS)


async def serve(name, port, address, link):
    transport = await open_transport(f"tcp-server:127.0.0.1:{port}")
    controller = FixedAddressController(
        name,
        host_source=transport.source,
        host_sink=transport.sink,
        link=link,
        public_address=address,
    )
    controller.random_address = hci.Address(address, hci.Address.PUBLIC_DEVICE_ADDRESS)
    # The controller only sends the older events that go without these features.
    controller.le_features &= ~hci.LeFeatureMask.LL_PRIVACY
    controller.le_features &= ~hci.LeFeatureMask.LE_EXTENDED_ADVERTISING
    return controller


async def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock-port", type=int, required=True)
    parser.add_argument("--home-port", type=int, required=True)
    args = parser.parse_args()

    link = LocalLink()
    controllers = [
        await serve("lock", args.lock_port, "C4:00:00:00:00:01", link),
        await serve("home", args.home_port, "C4:00:00:00:00:02", link),
    ]
    print("ready", flush=True)
    await asyncio.get_running_loop().create_future()
    del controllers


if __name__ == "__main__":
    asyncio.run(main())
