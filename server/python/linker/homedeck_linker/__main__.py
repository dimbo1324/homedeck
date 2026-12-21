import asyncio
import sys

from homedeck_common.logging import service
from homedeck_linker import SERVICE, __version__
from homedeck_linker.app import main

if __name__ == "__main__":
    sys.exit(asyncio.run(service(SERVICE, __version__, main)))
