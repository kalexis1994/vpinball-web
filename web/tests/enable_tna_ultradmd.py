"""Create a test-only TNA ZIP with its optional UltraDMD scoreboard enabled."""

from sys import argv
from zipfile import ZipFile


def enable_ultradmd(table: bytes) -> bytes:
    # Preserve VPX stream lengths and reject ambiguous or unexpected versions.
    disabled = b"Const UseUltraDMD = 0"
    if table.count(disabled) != 1:
        raise ValueError("Expected the stock UseUltraDMD setting in TNA VPW 2.3")
    return table.replace(disabled, b"Const UseUltraDMD = 1")


if __name__ == "__main__":
    with ZipFile(argv[1]) as source, ZipFile(argv[2], "x") as fixture:
        tables = [name for name in source.namelist() if name.lower().endswith(".vpx")]
        if len(tables) != 1:
            raise ValueError("Expected one VPX in the TNA ZIP")
        for name in source.namelist():
            data = source.read(name)
            fixture.writestr(name, enable_ultradmd(data) if name == tables[0] else data)
