import asyncio
import sys

from homedeck_linker.app import main

if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
