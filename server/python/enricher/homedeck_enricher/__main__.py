import asyncio
import sys

from homedeck_common.logging import service
from homedeck_enricher import __version__
from homedeck_enricher.app import SERVICE, run


def main() -> int:
    return asyncio.run(service(SERVICE, __version__, run))


if __name__ == "__main__":
    sys.exit(main())
