# NZXT Function Elite MiniTKL (VID 1E71 PID 212A) - read-only HID findings

Method: SetupDi enumeration of HID interfaces, CreateFile(access=0, share R|W), HidD_GetAttributes, HidD_Get*String, HidD_GetPreparsedData, HidP_GetCaps/ButtonCaps/ValueCaps. No writes, no reports sent. Tool: scratchpad nzxt\hid.ps1 (PowerShell + P/Invoke). Raw descriptor not available from user mode; report IDs reconstructed from caps.

Device: manufacturer "NZXT, Inc.", bcdDevice/version 0x0202. Serial string 4D67A996864ABF59A0ABBA0CFCB1A393 (same on all interfaces; product string on MI_01 is "NZXT KEYBOARD", others return the serial as product string).

## Interfaces (lengths in bytes, include report ID byte)

| Interface | UsagePage / Usage | In / Out / Feat | Report IDs |
|---|---|---|---|
| MI_00 (\kbd) boot keyboard | 0x0001 / 0x0006 | 9 / 2 / 0 | none (ID 0): in = mods + keys 0x00-0xFF range; out = LED page 0x08 |
| MI_01 vendor | **0xFFCA / 0x0001** | **64 / 64 / 0** | **0x43** in and out (1 button cap each, 1 data index each, unnamed usage 0) |
| MI_02 COL01 (\kbd) | 0x0001 / 0x0006 | 22 / 0 / 0 | 0x02 (NKRO bitmap, 160 data indices) |
| MI_02 COL02 | 0x000C / 0x0001 | 2 / 0 / 0 | 0x05 (consumer: 0xEA,0xE9,0xCD,0xB7,0xE2,0xB6,0xB5) |
| MI_02 COL03 | 0xFF01 / 0x0002 | 3 / 0 / 0 | 0x09 (input value, 2 x 8 bit, 0..255) |

No feature reports on any interface. No link collections beyond the top-level one.

## NZXT CAM
Installed: NZXT CAM 4.76.9 (C:\Program Files\NZXT CAM). At time of check no CAM or nzxt process and no nzxt service running.

## Comparison with known older protocol (MiniTKL 2105: iface 1, page 0xFFCA, report ID 0x43, 64-byte reports)
Same family. MI_01 on 212A matches exactly: usage page 0xFFCA, report ID 0x43, 64-byte input and output reports (ID + 63 payload), no feature reports, interface number 1. Differences are only PID, bcdDevice 0x0202, and extra interface MI_02 (NKRO keyboard, consumer, vendor 0xFF01 report 0x09). Whether the command payload layout (opcodes, RGB packet format) is identical is not determinable read-only; needs capture of CAM traffic or a test against the 2105 command set. Output report is write path: use WriteFile/HidD_SetOutputReport on MI_01 with 64 bytes starting 0x43.
