# Task Checklist

**Task:** Two old tests failed at random on busy CI machines (2026-12-12): the export's
cancellation at boundary 7 on macOS, two transcriptions at a time on Windows. Make them
independent of timing. The product is not changed.

**Date:** 2026-12-12
**Branch:** `test/deterministic-timing`

- [+] Causes: the cancelling thread could wake up inside the archiving step; two fake engines
      had 0.12 s to overlap
- [+] The export waits for the cancelling thread (a channel without a buffer)
- [+] A fake engine ends only after the wanted number ran at once; the ten-at-a-time test too
- [+] No assertion weakened; 60 runs of each under full processor load, none failed
- [+] Full gate by CI on Windows, Linux and macOS before the merge into `main`
