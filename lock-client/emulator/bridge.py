#!/usr/bin/env python3
"""Virtual phones for a lock that runs in Espressif's emulator.

esp-emu connects to port 9544 as the lock's Bluetooth radio, and a Matter
controller may use port 9545 as its own. Each connection to
port 9600 is one phone: it scans, connects and subscribes over virtual
Bluetooth, then passes message pieces on. See README.md beside this file.
"""

import asyncio
import sys

from bumble import hci
from bumble.controller import Controller
from bumble.device import Device, Peer
from bumble.host import Host
from bumble.link import LocalLink
from bumble.transport import open_transport

SERVICE = "4DB54A1D-8B4D-4962-9026-9C064F60FFD4"
TO_LOCK = "C275B3A7-4AEB-4042-8393-BF288F73925F"
FROM_LOCK = "EE8D4C6F-1C23-4E72-A829-D77853079987"
LOCK_ADDRESS = "00:11:22:33:44:55"
HOME_ADDRESS = "C4:00:00:00:00:02"
RADIO_PORT, HOME_PORT, PHONE_PORT = 9544, 9545, 9600
PHONES = 4


def fill_gaps():
    """Answer the housekeeping commands that Bumble's controller doesn't know."""

    def acknowledge(extra):
        def handler(self, command):
            handle = getattr(command, "connection_handle", None)
            if handle is None:
                handle = int.from_bytes((command.parameters or b"\0\0")[:2], "little")
            result = hci.HCI_GenericReturnParameters(data=bytes([0]) + extra(handle))
            if isinstance(command, hci.HCI_SyncCommand):
                return result
            self.send_hci_packet(
                hci.HCI_Command_Complete_Event(
                    num_hci_command_packets=1,
                    command_opcode=command.op_code,
                    return_parameters=result,
                )
            )
            return None

        return handler

    nothing = acknowledge(lambda _: b"")
    rssi = acknowledge(lambda handle: handle.to_bytes(2, "little") + bytes([256 - 60]))
    for name, handler in {
        "le_set_privacy_mode": nothing,
        "le_clear_resolving_list": nothing,
        "le_add_device_to_resolving_list": nothing,
        "le_remove_device_from_resolving_list": nothing,
        "read_rssi": rssi,
    }.items():
        if not hasattr(Controller, f"on_hci_{name}_command"):
            setattr(Controller, f"on_hci_{name}_command", handler)


class Link(LocalLink):
    """Bumble's virtual air, for a lock that uses two addresses.

    Bumble takes a sender's random address for all its data. Here data comes
    from the address that the connection was made with.
    """

    def send_acl_data(self, sender, destination, transport, data):
        connection = sender.le_connections.get(destination)
        receiver = self.find_le_controller(destination)
        if connection and receiver:
            asyncio.get_running_loop().call_soon(
                receiver.on_link_acl_data, connection.self_address, transport, data
            )


class HomeController(Controller):
    """The home app's radio. Its library expects a fixed address and older events."""

    def __init__(self, *args, **options):
        super().__init__(*args, public_address=HOME_ADDRESS, **options)
        self.random_address = hci.Address(HOME_ADDRESS, hci.Address.PUBLIC_DEVICE_ADDRESS)
        self.le_features &= ~hci.LeFeatureMask.LL_PRIVACY
        self.le_features &= ~hci.LeFeatureMask.LE_EXTENDED_ADVERTISING

    def on_hci_le_set_random_address_command(self, command):
        return hci.HCI_StatusReturnParameters(hci.HCI_ErrorCode.SUCCESS)


class Phone:
    def __init__(self, link, number):
        self.number = number
        self.busy = False
        address = f"C0:00:00:00:00:{number:02X}"
        controller = Controller(f"phone-{number}", link=link, public_address=address)
        host = Host()
        host.controller = controller
        controller.host = host
        self.device = Device(name=f"Phone {number}", address=hci.Address(address), host=host)

    async def find(self):
        found = asyncio.get_running_loop().create_future()

        def seen(advertisement):
            if SERVICE.replace("-", "").lower() in service_ids(advertisement) and not found.done():
                found.set_result(advertisement.address)

        self.device.on("advertisement", seen)
        await self.device.start_scanning()
        try:
            return await asyncio.wait_for(found, 20)
        finally:
            await self.device.stop_scanning()
            self.device.remove_listener("advertisement", seen)

    async def talk(self, reader, writer):
        for attempts_left in (2, 1, 0):
            connection = await self.device.connect(await self.find(), timeout=15)
            # Like on a real radio, the lock may just have stopped listening.
            try:
                await asyncio.wait_for(Peer(connection).request_mtu(515), 4)
                break
            except (TimeoutError, asyncio.TimeoutError):
                await connection.disconnect()
                if not attempts_left:
                    raise
        try:
            await self.carry(connection, reader, writer)
        finally:
            if not getattr(connection, "gone", False):
                await connection.disconnect()

    async def carry(self, connection, reader, writer):
        gone = asyncio.Event()

        def left(_reason):
            connection.gone = True
            gone.set()

        connection.on("disconnection", left)
        peer = Peer(connection)
        mtu = connection.att_mtu
        await peer.discover_services()
        service = next(s for s in peer.services if s.uuid == uuid(SERVICE))
        await service.discover_characteristics()
        to_lock = service.get_characteristics_by_uuid(uuid(TO_LOCK))[0]
        from_lock = service.get_characteristics_by_uuid(uuid(FROM_LOCK))[0]
        await from_lock.discover_descriptors()

        def news(piece):
            writer.write(len(piece).to_bytes(2, "little") + piece)

        await from_lock.subscribe(news)
        # The client starts once it knows how long a piece may be.
        writer.write(min(mtu - 3, 512).to_bytes(2, "little"))

        async def forward():
            while True:
                length = int.from_bytes(await reader.readexactly(2), "little")
                await to_lock.write_value(await reader.readexactly(length), with_response=True)

        tasks = [asyncio.ensure_future(forward()), asyncio.ensure_future(gone.wait())]
        await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)


def uuid(text):
    from bumble.core import UUID

    return UUID(text)


def service_ids(advertisement):
    """The advertised 128-bit services, as plain hex."""
    return [
        bytes(reversed(data)).hex()
        for kind, data in advertisement.data.ad_structures
        if kind in (0x06, 0x07)
    ]


async def main():
    fill_gaps()
    link = Link()
    phones = [Phone(link, number) for number in range(1, PHONES + 1)]
    for phone in phones:
        await phone.device.power_on()

    async def serve(reader, writer):
        phone = next((phone for phone in phones if not phone.busy), None)
        if not phone:
            print("all phones are busy", file=sys.stderr, flush=True)
        else:
            phone.busy = True
            try:
                await phone.talk(reader, writer)
            except Exception as error:  # The client sees a closed connection.
                print(f"phone {phone.number}: {error!r}", file=sys.stderr, flush=True)
            finally:
                phone.busy = False
        writer.close()

    await asyncio.start_server(serve, "127.0.0.1", PHONE_PORT)
    radio = await open_transport(f"tcp-server:127.0.0.1:{RADIO_PORT}")
    _lock = Controller(
        "lock",
        host_source=radio.source,
        host_sink=radio.sink,
        link=link,
        public_address=LOCK_ADDRESS,
    )
    home = await open_transport(f"tcp-server:127.0.0.1:{HOME_PORT}")
    _home = HomeController("home", host_source=home.source, host_sink=home.sink, link=link)
    print("ready", flush=True)
    await asyncio.get_running_loop().create_future()


if __name__ == "__main__":
    asyncio.run(main())
