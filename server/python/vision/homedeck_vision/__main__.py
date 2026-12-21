import asyncio
import sys

from homedeck_common.logging import service
from homedeck_vision import __version__
from homedeck_vision.app import SERVICE, run


def main() -> None:
    sys.exit(asyncio.run(service(SERVICE, __version__, run)))


if __name__ == "__main__":
    main()
