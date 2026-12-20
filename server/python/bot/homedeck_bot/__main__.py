import asyncio
import sys

from homedeck_bot.app import run


def main() -> None:
    sys.exit(asyncio.run(run()))


if __name__ == "__main__":
    main()
