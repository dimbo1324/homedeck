import asyncio
import sys

from homedeck_enricher.app import run


def main() -> int:
    return asyncio.run(run())


if __name__ == "__main__":
    sys.exit(main())
