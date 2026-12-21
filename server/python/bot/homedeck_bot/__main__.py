import asyncio
import sys

from homedeck_bot import __version__
from homedeck_bot.app import SERVICE, run
from homedeck_common.logging import service


def main() -> None:
    sys.exit(asyncio.run(service(SERVICE, __version__, run)))


if __name__ == "__main__":
    main()
