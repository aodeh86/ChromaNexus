# NZXT Function Elite MiniTKL (1E71:212A) - lighting protocol from CAM capture

Source: USBPcap capture, NZXT CAM 4.76.9, ~120 s. Device on bus 1 address 2 (no descriptor frames were captured, so identity is inferred from endpoints: interrupt IN 0x84 8-byte boot keyboard, interrupt OUT 0x03 / IN 0x82 64-byte vendor pair = MI_01, report ID 0x43). Only 45 vendor packets exist on that interface (15 OUT, 30 IN). Other devices in the capture (addr 6, 7, 8) are unrelated.

Legend: [O] observed in capture, [I] inferred, [?] unknown.

## Transport [O]
- Interface 1, report ID 0x43, 64-byte reports (byte 0 = 0x43), zero padded.
- Host writes interrupt OUT ep 0x03. Device answers on ep 0x82 twice:
  1. ~2 ms later: `43 e5 00 <echo of payload>` (e5 = "received/busy" marker [I])
  2. ~45 ms later: `43 82 00 01 <echo>` for 0x30/0x33, `43 81 00 01 <echo>` for 0x41 (01 = OK [I]; tail is a copy of the request buffer)
- CAM sent NO init/handshake on this interface at open and nothing at close [O]. First vendor packet appears 54 s in, only when the user changed a color. No firmware, save, flash, or commit command was seen [O].
- Commands are strictly request/ack, one at a time, ~5 s apart in the capture; tested faster rates unknown [?].

## Frame layout [O]
```
off 0   43            report ID
off 1   0x80 | N      N = payload length in bytes (payload = cmd..end)
off 2   00
off 3   cmd           0x30 / 0x33 / 0x41 seen
off 4.. args          N-1 bytes more, rest zero
```
Matches the 2105 layout `43 <0x80|len> 00 <cmd...>` [O]. No chunked (`43 81+len remaining 10`) transfers seen; largest frame was N=46 [O].

## Commands

### 0x30 - keyboard (per-key backlight) static color [O]
`30 P 01 mask[18] R G B` , N = 24
- P = profile slot, always 00 [O]. 01 = mode "static" [I].
- mask = 144-bit per-key bitmap; CAM sends `ff ff ff 5f ff ff ff 6f fd 6f 27 76 08 43 08 40 00 00` (88 bits set = all physical keys) [O]. Bit-to-key mapping not determined [?].
- R G B follow the mask directly.

Captured:
```
red   t=54.49  43 98 00 30 00 01 ffffff5f ffffff6f fd6f2776 08430840 0000 ff0000
blue  t=59.95  43 98 00 30 00 01 ffffff5f ffffff6f fd6f2776 08430840 0000 0000ff
green t=65.08  43 98 00 30 00 01 ffffff5f ffffff6f fd6f2776 08430840 0000 28ff00
```
(green was #28FF00 as picked in CAM; the other two are pure.) The device acks each [O].

### 0x41 - brightness [O]
`41 AREA LEVEL` , N = 3
- AREA 00 = keyboard, 01 = perimeter [I, from which sliders the user moved; 00 values correlate with the keyboard-brightness change at 70-74 s, 01 with later perimeter changes].
- LEVEL 0x00-0x64 (percent) [O values 0x13, 0x0f, 0x64, 0x0d].
```
t=70.65 43 83 00 41 00 13   kbd 19%
t=73.28 43 83 00 41 00 0f   kbd 15%
t=74.07 43 83 00 41 00 64   kbd 100%
t=75.56 43 83 00 41 01 0f   perim 15%
t=77.73 43 83 00 41 01 64   perim 100%
t=87.11 43 83 00 41 01 0d   perim 13%
t=89.03 43 83 00 41 01 64   perim 100%
```
Ack for 0x41: `43 81 00 01 00 13 ...` (len byte 0x81, first payload byte 01 = OK, remainder echoes the request) [O].

### 0x33 - perimeter (edge light) effect [O structure, I semantics]
`33 P MODE mask[6] pad[12] ...params... ` 
- mask = `ff ff ff ff ff 1f` = 45 LEDs [I: perimeter LED count, 45 bits].
- MODE seen: 03 and 05 [O]. Effect names unknown [?]; MODE 01 probably static, NOT observed [?].
- Mode 03: after mask 12 zeros, then `64 04 N stops...`
- Mode 05: after mask 13 zeros, then `46 01 04 N stops...`; `46 01 00` (no stops) also seen (frame N=25).
- stop = 4 bytes `R G B POS`, POS 00..ff gradient position [I; confirmed by 5-stop frame with POS 00,3f,7f,bf,ff].
```
t=81.32 43 a0 00 33 00 03 ffffffffff1f 00*12 64 04 02 9000ff00 ff9f00ff
t=84.83 43 a0 00 33 00 03 ffffffffff1f 00*12 64 04 02 ff000000 0000ffff   (red->blue)
t=96.34 43 99 00 33 00 05 ffffffffff1f 00*13 46 01 00
t=99.61 43 ae 00 33 00 05 ffffffffff1f 00*13 46 01 04 05 7800fc00 ff50003f ff0da77f ffd200bf 39fb00ff
t=102.13 43 a2 00 33 00 05 ffffffffff1f 00*13 46 01 04 02 ff000000 0000ffff
```
A true perimeter "static color" was not captured (user apparently used multi-stop modes). Likely a 1-stop or MODE 01 frame, unverified: do not guess on hardware without a further capture.

## Persistence [?]
No save/commit command seen, yet P=00 suggests profile slot 0, so writes may go to onboard profile (possibly flash). Cannot be determined from capture. Test one write and replug to see if it persists. Unknown commands and anything with a different profile slot or opcode: DO NOT SEND. Specifically never send anything not listed here (firmware/flash/DFU opcodes, report IDs other than 0x43).

## Minimal sequence (derived, only observed frames reproduced)
No init needed [O]. For each command: write 64-byte report (0x43 + 63 bytes), read ack on IN ep (wait for `43 82 00 01...`, ~50 ms), wait before next.
- (a) Keyboard static color: `43 98 00 30 00 01 <mask 18> RR GG BB` zero-pad to 64 [O].
- (c) Brightness: `43 83 00 41 AREA LL` pad [O].
- (b) Perimeter static [I]: unverified; closest observed is mode 03 with two identical stops, `33 00 03 ffffffffff1f 00*12 64 04 02 RR GG BB 00 RR GG BB ff`, N=32 (0xa0). Unverified.
- Per-key/direct streaming: not observed; mask is all-on so per-key colors would need a different cmd [?]. Rate untested.

## Feasibility
A safe driver for keyboard static color + brightness is feasible with high confidence (frames fully observed, three colors, no init). Perimeter: moderate - frame structure known, static mode unconfirmed. Persistence unknown. Capture another session with CAM perimeter set to "Static" plus a per-key page if available.

## Appendix: keyboard interface traffic (addr 2; trailing zeros trimmed)
```
 182070 t=  54.485 OUT 439800300001ffffff5fffffff6ffd6f2776084308400000ff
 182080 t=  54.487 IN  43e500300001ffffff5fffffff6ffd6f2776084308400000ff
 182227 t=  54.532 IN  438200010001ffffff5fffffff6ffd6f2776084308400000ff
 200932 t=  59.950 OUT 439800300001ffffff5fffffff6ffd6f27760843084000000000ff
 200943 t=  59.952 IN  43e500300001ffffff5fffffff6ffd6f27760843084000000000ff
 201085 t=  59.996 IN  438200010001ffffff5fffffff6ffd6f27760843084000000000ff
 218972 t=  65.083 OUT 439800300001ffffff5fffffff6ffd6f277608430840000028ff
 218980 t=  65.085 IN  43e500300001ffffff5fffffff6ffd6f277608430840000028ff
 219123 t=  65.130 IN  438200010001ffffff5fffffff6ffd6f277608430840000028ff
 239438 t=  70.648 OUT 438300410013
 239449 t=  70.650 IN  43e500410013
 239596 t=  70.695 IN  438100010013
 249197 t=  73.281 OUT 43830041000f
 249200 t=  73.282 IN  43e50041000f
 249358 t=  73.327 IN  43810001000f
 252038 t=  74.068 OUT 438300410064
 252046 t=  74.070 IN  43e500410064
 252221 t=  74.115 IN  438100010064
 257380 t=  75.563 OUT 43830041010f
 257387 t=  75.565 IN  43e50041010f
 257557 t=  75.610 IN  43810001010f
 265305 t=  77.729 OUT 438300410164
 265309 t=  77.731 IN  43e500410164
 265486 t=  77.776 IN  438100010164
 279251 t=  81.322 OUT 43a000330003ffffffffff1f0000000000000000000000006404029000ff00ff9f00ff
 279254 t=  81.323 IN  43e500330003ffffffffff1f0000000000000000000000006404029000ff00ff9f00ff
 279369 t=  81.368 IN  438200010003ffffffffff1f0000000000000000000000006404029000ff00ff9f00ff
 293282 t=  84.831 OUT 43a000330003ffffffffff1f000000000000000000000000640402ff0000000000ffff
 293285 t=  84.833 IN  43e500330003ffffffffff1f000000000000000000000000640402ff0000000000ffff
 293424 t=  84.877 IN  438200010003ffffffffff1f000000000000000000000000640402ff0000000000ffff
 301934 t=  87.108 OUT 43830041010d
 301943 t=  87.110 IN  43e50041010d
 302092 t=  87.155 IN  43810001010d
 308792 t=  89.028 OUT 438300410164
 308796 t=  89.030 IN  43e500410164
 308939 t=  89.075 IN  438100010164
 335580 t=  96.343 OUT 439900330005ffffffffff1f000000000000000000000000004601
 335583 t=  96.345 IN  43e500330005ffffffffff1f000000000000000000000000004601
 335695 t=  96.390 IN  438200010005ffffffffff1f000000000000000000000000004601
 346988 t=  99.612 OUT 43ae00330005ffffffffff1f00000000000000000000000000460104057800fc00ff50003fff0da77fffd200bf39fb00ff
 347000 t=  99.614 IN  43e500330005ffffffffff1f00000000000000000000000000460104057800fc00ff50003fff0da77fffd200bf39fb00ff
 347141 t=  99.659 IN  438200010005ffffffffff1f00000000000000000000000000460104057800fc00ff50003fff0da77fffd200bf39fb00ff
 356385 t= 102.128 OUT 43a200330005ffffffffff1f0000000000000000000000000046010402ff0000000000ffff
 356391 t= 102.130 IN  43e500330005ffffffffff1f0000000000000000000000000046010402ff0000000000ffff
 356537 t= 102.175 IN  438200010005ffffffffff1f0000000000000000000000000046010402ff0000000000ffff
```

## Perimeter (static) - from second capture (nzxt-perim.pcap)
Keyboard re-enumerated at bus 1 address 10 (same OUT 0x03 / IN 0x82 pair). 71 OUT + 170 IN vendor reports. Only the perimeter was changed by the user.

### Static perimeter color - opcode 0x33, MODE 01 [O]
`43 98 00 33 00 01 ff ff ff ff ff 1f <12 x 00> R G B` , N = 24 (0x98), rest zero. Same shape as 0x30 (keyboard) with the 45-bit perimeter mask. Mode 01 = static [O frames, meaning I].
```
t=48.61 purple  43 98 00 33 00 01 ffffffffff1f 000000000000000000000000 510079
t=50.98 red     43 98 00 33 00 01 ffffffffff1f 000000000000000000000000 ff0000
t=57.42 blue    43 98 00 33 00 01 ffffffffff1f 000000000000000000000000 0000ff
t=61.04 green   43 98 00 33 00 01 ffffffffff1f 000000000000000000000000 3e9f2d
```
Each OUT is answered by `43 e5 00 <echo>` (~1.5 ms) and `43 82 00 01 <echo>` (~45 ms) [O]. The purple frame was the CAM mode switch to Static carrying the previously stored color; at 41.98 an effect frame `33 00 05 mask <13x00> 46 0a 02 51 00 79` preceded it [O, meaning unknown].

No per-zone or per-LED perimeter format appeared: all perimeter writes use the full 45-bit mask [O]. A partial mask would presumably address LEDs individually [I, untested].

### Init sequence at CAM open (t=34.43-34.89) [O]
All are short requests (N=1-4) with long replies, apparently reads; no writes except the 0x33 effect/static frames later. Replies mostly `43 e5 00 <echo>` then data. Observed OUT payloads (after `43 8N 00`):
`03`, `02`, `01` (replies: serial string 4d67a996864abf59a0abba0cfcb1a393, fw/version `86 00 02 02 0e 00 04 10`), `09 01`, `44`, `40 01`, `40 00`, `48`, `54 P`, `56 P` and `5c P`/`5a P` for P=0..3, `75 21 P` (P=0..3), `53 P`, `51 P 5c 00/01`, `97 P 5c 00/01`, `88 02 P`, `31 P`, `34 P`, `38 P`, `55 00 00`, `57 00 00`.
- `75 21 P` / `53 P` replies are multi-report dumps `43 3d 06..01 ...` and `43 37 00 5e ...` (per-key tables: repeated `kk 00 00 04 00`/`kk 02 27 14 00` entries per profile P=0..3) [O]; `88 02 P` returns `43 92 00 01 P 03 00 00 00 70 70 ...31 33` [O].
- Meaning of every opcode is [I] guess (profile/identity/configuration reads). 4 profile slots (0..3) exist [I]. Opcodes `0x75`, `0x53`, `0x88`, `0x97`, `0x51`, `0x5a/5c/54/56`, `0x31/34/38`, `0x55`, `0x57`, `0x40`, `0x44`, `0x48`, `0x09` have unknown effect: DO NOT SEND (could be profile select/save/write; not proven to be read-only).
- Nothing was sent at CAM close, and no explicit save/commit/flash/firmware frame was seen [O]. Init is not required for lighting writes (first capture had none) [O from capture 1].

### Minimal safe packet: whole perimeter one color
```
43 98 00 33 00 01 ff ff ff ff ff 1f 00 00 00 00 00 00 00 00 00 00 00 00 RR GG BB  (zero pad to 64 bytes)
```
Confidence: high (4 observed frames, ack confirmed, same layout as the proven keyboard 0x30 frame). Persistence to flash still unknown (profile byte 00; CAM sends no save). Send one write at a time and wait for the `43 82 00 01` ack (~50 ms).

### Appendix: perimeter capture vendor traffic (addr 10; trailing zeros trimmed, truncated to 60 hex chars)
```
  38217 t=  34.429 OUT 43810003
  38221 t=  34.431 IN  43e50003
  38223 t=  34.432 IN  4390004d67a996864abf59a0abba0cfcb1a393
  38225 t=  34.432 OUT 43810002
  38227 t=  34.434 IN  43e50002
  38230 t=  34.435 IN  43810001
  38233 t=  34.435 OUT 43810001
  38235 t=  34.437 IN  43e50001
  38237 t=  34.438 IN  43860002020e000410
  38239 t=  34.438 OUT 4382000901
  38242 t=  34.440 IN  43e5000901
  38245 t=  34.441 IN  43840001010001
  38259 t=  34.472 OUT 43810044
  38261 t=  34.474 IN  43e50044
  38264 t=  34.475 IN  4381
  38267 t=  34.475 OUT 4382004001
  38269 t=  34.477 IN  43e5004001
  38271 t=  34.478 IN  4381006401
  38273 t=  34.478 OUT 43820040
  38276 t=  34.480 IN  43e50040
  38279 t=  34.481 IN  43810050
  38281 t=  34.481 OUT 43810048
  38283 t=  34.483 IN  43e50048
  38285 t=  34.484 IN  43810013
  38287 t=  34.484 OUT 43820054
  38291 t=  34.486 IN  43e50054
  38293 t=  34.487 IN  43830001
  38295 t=  34.487 OUT 43820056
  38297 t=  34.489 IN  43e50056
  38300 t=  34.490 IN  43830001
  38302 t=  34.490 OUT 4382005401
  38305 t=  34.492 IN  43e5005401
  38307 t=  34.493 IN  4383000101
  38309 t=  34.493 OUT 4382005601
  38312 t=  34.495 IN  43e5005601
  38315 t=  34.496 IN  4383000101
  38317 t=  34.496 OUT 4382005402
  38319 t=  34.498 IN  43e5005402
  38321 t=  34.499 IN  4383000102
  38323 t=  34.499 OUT 4382005602
  38327 t=  34.501 IN  43e5005602
  38329 t=  34.502 IN  4383000102
  38331 t=  34.502 OUT 4382005403
  38333 t=  34.504 IN  43e5005403
  38336 t=  34.505 IN  4383000103
  38339 t=  34.505 OUT 4382005603
  38341 t=  34.507 IN  43e5005603
  38343 t=  34.508 IN  4383000103
  38345 t=  34.508 OUT 4382005c
  38348 t=  34.510 IN  43e5005c
  38351 t=  34.511 IN  438300010003
  38353 t=  34.511 OUT 4382005c01
  38355 t=  34.513 IN  43e5005c01
  38357 t=  34.514 IN  438300010103
  38359 t=  34.514 OUT 4382005c02
  38363 t=  34.516 IN  43e5005c02
  38365 t=  34.517 IN  438300010203
  38367 t=  34.517 OUT 4382005c03
  38369 t=  34.519 IN  43e5005c03
  38372 t=  34.520 IN  438300010303
  38374 t=  34.520 OUT 4382005a
  38377 t=  34.522 IN  43e5005a
  38379 t=  34.523 IN  43830001003c
  38381 t=  34.523 OUT 4382005a01
  38384 t=  34.525 IN  43e5005a01
  38387 t=  34.526 IN  43830001010f
  38389 t=  34.527 OUT 4382005a02
  38391 t=  34.528 IN  43e5005a02
  38393 t=  34.529 IN  43830001020f
  38395 t=  34.529 OUT 4382005a03
  38399 t=  34.531 IN  43e5005a03
  38401 t=  34.532 IN  43830001030f
  38443 t=  34.631 OUT 4383007521
  38445 t=  34.633 IN  43e5007521
  38447 t=  34.634 IN  43bd07016000000004001000000400200000040030000004004000000400
  38450 t=  34.635 IN  433d0600420000040051000004000f000004002e00000400020000040012
  38453 t=  34.636 IN  433d05030000040013000004002300000400330000040044000004005402
  38455 t=  34.637 IN  433d040000040055000004001d022714004e000004000500000400150000
  38457 t=  34.638 IN  433d03000400160000040026000004003600000400470000040059000004
  38459 t=  34.639 IN  433d0204005a000004002d00000400680000040008000004001800000400
  38462 t=  34.640 IN  433d01001900000400290000040039000004004a000004005d000004003c
  38465 t=  34.641 IN  4337005e00000400ff02271400ff022714000b000004001b000004002b00
  38467 t=  34.641 OUT 43820053
  38469 t=  34.643 IN  43e50053
  38477 t=  34.656 IN  43880001005c00045c0104
  38479 t=  34.656 OUT 43840051005c
  38481 t=  34.658 IN  43e50051005c
  38483 t=  34.659 IN  4384000100045f
  38485 t=  34.659 OUT 43840097005c
  38489 t=  34.661 IN  43e50097005c
  38491 t=  34.662 IN  43820002005c
  38493 t=  34.662 OUT 43840051005c01
  38495 t=  34.664 IN  43e50051005c01
  38498 t=  34.665 IN  4384000100045f
  38501 t=  34.665 OUT 43840097005c01
  38503 t=  34.667 IN  43e50097005c01
  38505 t=  34.668 IN  43820002005c01
  38507 t=  34.668 OUT 4383008802
  38510 t=  34.670 IN  43e5008802
  38513 t=  34.671 IN  439200010003
  38515 t=  34.671 OUT 438300752101
  38517 t=  34.673 IN  43e500752101
  38520 t=  34.675 IN  43bd07016000022714001002271400200227140030022714004002271400
  38523 t=  34.676 IN  433d0600420227140051022714000f022714002e02271400020227140012
  38525 t=  34.677 IN  433d05030227140013022714002302271400330227140044022714005402
  38527 t=  34.678 IN  433d040227140055022714001d022714004e022714000502271400150227
  38529 t=  34.679 IN  433d03271400160227140026022714003602271400470227140059022714
  38532 t=  34.680 IN  433d0214005a022714002d02271400680227140008022714001802271400
  38535 t=  34.681 IN  433d01001902271400290227140039022714004a022714005d022714003c
  38537 t=  34.682 IN  4337005e02271400ff02271400ff022714000b022714001b022714002b02
  38539 t=  34.682 OUT 4382005301
  38541 t=  34.684 IN  43e5005301
  38549 t=  34.697 IN  43880001015c00045c0104
  38551 t=  34.697 OUT 43840051015c
  38553 t=  34.699 IN  43e50051015c
  38556 t=  34.700 IN  4384000101045f
  38558 t=  34.700 OUT 43840097015c
  38561 t=  34.702 IN  43e50097015c
  38563 t=  34.703 IN  43820002015c
  38565 t=  34.703 OUT 43840051015c01
  38568 t=  34.705 IN  43e50051015c01
  38571 t=  34.706 IN  4384000101045f
  38573 t=  34.706 OUT 43840097015c01
  38575 t=  34.708 IN  43e50097015c01
  38577 t=  34.709 IN  43820002015c01
  38579 t=  34.709 OUT 438300880201
  38583 t=  34.711 IN  43e500880201
  38585 t=  34.712 IN  439200010103000000707000000070700000003133
  38587 t=  34.712 OUT 438300752102
  38589 t=  34.714 IN  43e500752102
  38593 t=  34.716 IN  43bd07016000022714001002271400200227140030022714004002271400
  38595 t=  34.717 IN  433d0600420227140051022714000f022714002e02271400020227140012
  38597 t=  34.718 IN  433d05030227140013022714002302271400330227140044022714005402
  38599 t=  34.719 IN  433d040227140055022714001d022714004e022714000502271400150227
  38602 t=  34.720 IN  433d03271400160227140026022714003602271400470227140059022714
  38605 t=  34.721 IN  433d0214005a022714002d02271400680227140008022714001802271400
  38607 t=  34.722 IN  433d01001902271400290227140039022714004a022714005d022714003c
  38609 t=  34.723 IN  4337005e02271400ff02271400ff022714000b022714001b022714002b02
  38611 t=  34.723 OUT 4382005302
  38614 t=  34.725 IN  43e5005302
  38621 t=  34.738 IN  43880001025c00045c0104
  38623 t=  34.738 OUT 43840051025c
  38626 t=  34.740 IN  43e50051025c
  38629 t=  34.741 IN  4384000102045f
  38631 t=  34.741 OUT 43840097025c
  38633 t=  34.743 IN  43e50097025c
  38635 t=  34.744 IN  43820002025c
  38637 t=  34.744 OUT 43840051025c01
  38641 t=  34.746 IN  43e50051025c01
  38643 t=  34.747 IN  4384000102045f
  38645 t=  34.747 OUT 43840097025c01
  38647 t=  34.749 IN  43e50097025c01
  38650 t=  34.750 IN  43820002025c01
  38652 t=  34.750 OUT 438300880202
  38655 t=  34.752 IN  43e500880202
  38657 t=  34.753 IN  439200010203000000707000000070700000003133
  38659 t=  34.753 OUT 438300752103
  38662 t=  34.755 IN  43e500752103
  38665 t=  34.757 IN  43bd07016000022714001002271400200227140030022714004002271400
  38667 t=  34.758 IN  433d0600420227140051022714000f022714002e02271400020227140012
  38669 t=  34.759 IN  433d05030227140013022714002302271400330227140044022714005402
  38672 t=  34.760 IN  433d040227140055022714001d022714004e022714000502271400150227
  38675 t=  34.761 IN  433d03271400160227140026022714003602271400470227140059022714
  38677 t=  34.762 IN  433d0214005a022714002d02271400680227140008022714001802271400
  38679 t=  34.763 IN  433d01001902271400290227140039022714004a022714005d022714003c
  38681 t=  34.764 IN  4337005e02271400ff02271400ff022714000b022714001b022714002b02
  38683 t=  34.764 OUT 4382005303
  38687 t=  34.766 IN  43e5005303
  38693 t=  34.779 IN  43880001035c00045c0104
  38695 t=  34.779 OUT 43840051035c
  38699 t=  34.781 IN  43e50051035c
  38701 t=  34.782 IN  4384000103045f
  38703 t=  34.782 OUT 43840097035c
  38705 t=  34.784 IN  43e50097035c
  38708 t=  34.785 IN  43820002035c
  38711 t=  34.785 OUT 43840051035c01
  38713 t=  34.787 IN  43e50051035c01
  38715 t=  34.788 IN  4384000103045f
  38717 t=  34.788 OUT 43840097035c01
  38720 t=  34.790 IN  43e50097035c01
  38723 t=  34.791 IN  43820002035c01
  38725 t=  34.791 OUT 438300880203
  38727 t=  34.793 IN  43e500880203
  38729 t=  34.794 IN  439200010303000000707000000070700000003133
  38731 t=  34.795 OUT 43820031
  38735 t=  34.796 IN  43e50031
  38737 t=  34.797 IN  439800010001ffffff5fffffff6ffd6f277608430840000000ff46
  38739 t=  34.797 OUT 43820034
  38741 t=  34.799 IN  43e50034
  38744 t=  34.800 IN  43a200010005ffffffffff1f0000000000000000000000000046010402ff
  38747 t=  34.800 OUT 43820038
  38749 t=  34.802 IN  43e50038
  38751 t=  34.803 IN  439c000100070000000004000e000000000000000000000046000302ffe5
  38753 t=  34.803 OUT 4382003101
  38756 t=  34.805 IN  43e5003101
  38759 t=  34.806 IN  439800010101ffffff5fffffff7fff6f27f6084309c0fe0fffffff
  38761 t=  34.806 OUT 4382003401
  38763 t=  34.808 IN  43e5003401
  38765 t=  34.809 IN  43a400010103ffffffffffffffffffffffffffffffffffff640403d255ff
  38767 t=  34.809 OUT 4382003801
  38771 t=  34.811 IN  43e5003801
  38773 t=  34.812 IN  439800010108ffffff5fffffff7fff6f27f6084309c0fe0f05
  38775 t=  34.812 OUT 4382003102
  38777 t=  34.814 IN  43e5003102
  38780 t=  34.815 IN  43b200010205ffffff5fffffff7fff6f27f6084309c0fe0f01320104060d
  38783 t=  34.815 OUT 4382003402
  38785 t=  34.817 IN  43e5003402
  38787 t=  34.818 IN  43ac00010203ffffffffffffffffffffffffffffffffffff50040562aabb
  38789 t=  34.818 OUT 4382003802
  38792 t=  34.820 IN  43e5003802
  38795 t=  34.821 IN  43aa00010207ffffff5fffffff7fff6f27f6084309c0fe0f1e0004040400
  38797 t=  34.821 OUT 4382003103
  38799 t=  34.823 IN  43e5003103
  38801 t=  34.824 IN  439f0001030bffffff5fffffff7fff6f27f6084309c0fe0f0102ff430080
  38803 t=  34.824 OUT 4382003403
  38807 t=  34.826 IN  43e5003403
  38809 t=  34.827 IN  43b200010305ffffffffffffffffffffffffffffffffffff0137010406ff
  38811 t=  34.827 OUT 4382003803
  38813 t=  34.829 IN  43e5003803
  38816 t=  34.830 IN  4382000203
  38823 t=  34.840 OUT 43830055
  38825 t=  34.842 IN  43e50055
  38845 t=  34.886 IN  43820001
  38847 t=  34.886 OUT 43830057
  38849 t=  34.888 IN  43e50057
  38869 t=  34.933 IN  43820001
  45989 t=  41.979 OUT 439c00330005ffffffffff1f00000000000000000000000000460a025100
  45992 t=  41.980 IN  43e500330005ffffffffff1f00000000000000000000000000460a025100
  46011 t=  42.024 IN  438200010005ffffffffff1f00000000000000000000000000460a025100
  54121 t=  48.612 OUT 439800330001ffffffffff1f000000000000000000000000510079
  54123 t=  48.614 IN  43e500330001ffffffffff1f000000000000000000000000510079
  54143 t=  48.659 IN  438200010001ffffffffff1f000000000000000000000000510079
  56369 t=  50.976 OUT 439800330001ffffffffff1f000000000000000000000000ff
  56371 t=  50.977 IN  43e500330001ffffffffff1f000000000000000000000000ff
  56391 t=  51.022 IN  438200010001ffffffffff1f000000000000000000000000ff
  60591 t=  57.419 OUT 439800330001ffffffffff1f0000000000000000000000000000ff
  60594 t=  57.420 IN  43e500330001ffffffffff1f0000000000000000000000000000ff
  60615 t=  57.465 IN  438200010001ffffffffff1f0000000000000000000000000000ff
  62813 t=  61.039 OUT 439800330001ffffffffff1f0000000000000000000000003e9f2d
  62816 t=  61.040 IN  43e500330001ffffffffff1f0000000000000000000000003e9f2d
  62837 t=  61.085 IN  438200010001ffffffffff1f0000000000000000000000003e9f2d
```

## Onboard effects (third capture, nzxt-fx.pcap)
Keyboard at bus 1 address 10. CAM cycled KEYS effects (t=59-120 s), then PERIMETER effects (t=127-175 s), brightness at 105-108 and 178-182 s. The user did not give the effect order, so mode names below are guesses from parameters. Every effect is ONE write (one 0x30/0x33/0x37 frame, ack `43 82 00 01 <echo>` ~45 ms later); no streaming [O]. After the init reads (t<29 s) CAM sent only 0x30/0x33/0x37/0x41 writes; no profile select, save, flash, or commit frame was seen [O].

### Common frame [O]
- Keys: opcode 0x30 (and 0x37 for key-reactive modes), `43 <0x80|N> 00 <op> 00 MODE <mask 18 B> <params>`; mask = `ff ff ff 5f ff ff ff 6f fd 6f 27 76 08 43 08 40 00 00`.
- Perimeter: opcode 0x33, `43 <0x80|N> 00 33 00 MODE ff ff ff ff ff 1f <12 x 00> <params>`.
- Params are identical between the keys and perimeter versions of a mode (same MODE byte, same layout) [O].
- 0x37 (keys only, 3 modes) is not seen on the perimeter [O].

### Parameter vocabulary (inferred)
Parameters appear as `[speed/aux bytes] [color block]`. Color block variants seen:
- `00` : none, firmware default colors (e.g. rainbow) [O]
- `02 R G B` : one color [O in 0x37 and mode 05]
- `04 N <N x (R G B POS)>` : N gradient stops, POS 00..ff [O; 5-stop and 2-stop seen]
- `03 N <N x (R G B)>` : N plain colors [O in mode 04, N=10]
Speed byte: 0x46 default and CAM slider changes it (0x64, 0x32, 0x1b, 0x16 seen) [O values; scale meaning I]. Byte after speed in mode 03: 00 or 01 = direction [I].

### Mode table
| Area | Op | MODE | Params after mask (hex, from capture) | Guess | Conf. |
|---|---|---|---|---|---|
| keys, perim | 30 / 33 | 01 | `R G B` (static, captures 1-2) | Static | high |
| keys, perim | 30 / 33 | 03 | `64 04 05 7800fc00 ff50003f ff0da77f ffd200bf 39fb00ff` ; also `64 00`, `32 00`, `64 01`, `1b 01`, `16 01` (no colors) ; `64 04 02 00ffd300 0d00ffff` | Wave: speed + direction + optional gradient stops (default colors = rainbow) | medium |
| keys, perim | 30 / 33 | 04 | `46 00` ; `46 01` ; `46 03 0a ff0000 ff7f00 ffff00 7fff00 00ff00 00ff7f 00ffff 007fff 0000ff 8b00ff` | Spectrum / color cycle (speed, dir, 10-color list) | medium-low |
| keys, perim | 30 / 33 | 05 | `00 46 01 00` ; `00 46 0a 02 510079` ; `00 46 01 04 05 <5 stops>` ; also `01 46 01 00` | Pulse/flow type with aux byte first, then speed, color block | low |
| keys, perim | 30 / 33 | 0a | `00 46 04 05 <5 stops>` ; `01 46 04 05 <5 stops>` ; `01 46 00` ; `01 46 01` (perimeter) | Gradient shift (aux byte 00/01 = direction/flag) | low |
| keys, perim | 30 / 33 | 0b | `00 02 9000ff00 ff9f00ff` ; perimeter also `02 02 9000ff00 ff9f00ff` | Breathing / two-color fade (first byte likely speed 00..?) | low |
| keys only | 37 | 07 | `46 00 03 02 ffe500` | Key-reactive (typing) variant | low |
| keys only | 37 | 08 | `46 00 02 510079` | Key-reactive variant with one color (ripple?) | low |
| keys only | 37 | 09 | `46 00 01 02 510079` | Key-reactive variant (ripple/fade?) | low |

Full examples (copied):
```
keys 0b   43 9f 00 30 00 0b ffffff5fffffff6ffd6f277608430840 0000 00 02 9000ff00 ff9f00ff
keys 03   43 ac 00 30 00 03 <mask> 64 04 05 7800fc00 ff50003f ff0da77f ffd200bf 39fb00ff
keys 04   43 b6 00 30 00 04 <mask> 46 03 0a ff0000 ff7f00 ffff00 7fff00 00ff00 00ff7f 00ffff 007fff 0000ff 8b00ff
keys 05   43 99 00 30 00 05 <mask> 00 46 01 00
keys 0a   43 ad 00 30 00 0a <mask> 00 46 04 05 <5 stops>
keys 37/8 43 9b 00 37 00 08 <mask> 46 00 02 510079
perim 03  43 ac 00 33 00 03 ffffffffff1f 00*12 64 04 05 <5 stops>
perim 03 slow  33 00 03 ffffffffff1f 00*12 32 00
perim 04  33 00 04 ffffffffff1f 00*12 46 00
perim 0b  33 00 0b ffffffffff1f 00*12 00 02 9000ff00 ff9f00ff
```
Brightness unchanged: `41 00 LL` keys, `41 01 LL` perimeter (seen 0x64, 0x32, 0x52, 0x0f). Brightness is separate from effect frames [O].

### Safe choices (observed, one write each)
- Static: 30/33 MODE 01 `R G B` - high confidence.
- Wave/rainbow: MODE 03, params `46 00` (default colors, speed 0x46, direction 00) - frame observed with speed/dir values 64/32/1b/16 and 00/01, but the exact "default rainbow" frame was `64 00` on the perimeter [O]; medium.
- Spectrum cycle: MODE 04 `46 00` - observed, medium-low (name uncertain).
- Breathing: MODE 0b is the only two-color-fade-looking mode - low; verify visually before shipping.
- Everything else: verify by sending the captured frame once and watching the device.

### DO-NOT-SEND (all from init/read phase, unknown effect)
Opcodes 0x01, 0x02, 0x03, 0x09, 0x31, 0x34, 0x38, 0x40, 0x44, 0x48, 0x51, 0x53, 0x54, 0x55, 0x56, 0x57, 0x5a, 0x5c, 0x75, 0x88, 0x97. They may select or write profiles. The byte after the opcode in effect frames (P=00) is a profile index in all captures; never change it.

### Appendix: effect writes only (full frames, trailing zeros trimmed)
```
t=  59.87 439f0030000bffffff5fffffff6ffd6f277608430840000000029000ff00ff9f00ff
t=  66.78 43ac00300003ffffff5fffffff6ffd6f27760843084000006404057800fc00ff50003fff0da77fffd200bf39fb00ff
t=  72.74 439700300004ffffff5fffffff6ffd6f27760843084000004600
t=  81.03 439700300004ffffff5fffffff6ffd6f27760843084000004601
t=  83.17 43b600300004ffffff5fffffff6ffd6f277608430840000046030aff0000ff7f00ffff007fff0000ff0000ff7f00ffff007fff0000ff8b00ff
t=  86.33 43ad0030000affffff5fffffff6ffd6f2776084308400000004604057800fc00ff50003fff0da77fffd200bf39fb00ff
t=  93.77 439900300005ffffff5fffffff6ffd6f277608430840000000460100
t=  99.19 439c00300005ffffff5fffffff6ffd6f277608430840000000460a02510079
t= 100.72 43ae00300005ffffff5fffffff6ffd6f277608430840000000460104057800fc00ff50003fff0da77fffd200bf39fb00ff
t= 105.07 438300410064
t= 106.29 438300410032
t= 108.04 438300410064
t= 111.66 439b00370008ffffff5fffffff6ffd6f2776084308400000460002510079
t= 115.76 439c00370009ffffff5fffffff6ffd6f277608430840000046000102510079
t= 119.74 439c00370007ffffff5fffffff6ffd6f277608430840000046000302ffe500
t= 127.20 439f0033000bffffffffff1f00000000000000000000000000029000ff00ff9f00ff
t= 130.72 439f0033000bffffffffff1f00000000000000000000000002029000ff00ff9f00ff
t= 133.10 43ac00330003ffffffffff1f0000000000000000000000006404057800fc00ff50003fff0da77fffd200bf39fb00ff
t= 137.68 43a000330003ffffffffff1f00000000000000000000000064040200ffd3000d00ffff
t= 138.90 43a000330003ffffffffff1f000000000000000000000000640402ff0000000000ffff
t= 142.05 439700330003ffffffffff1f0000000000000000000000006400
t= 143.41 439700330003ffffffffff1f0000000000000000000000003200
t= 143.59 439700330003ffffffffff1f0000000000000000000000003200
t= 146.59 439700330003ffffffffff1f0000000000000000000000006400
t= 148.19 439700330003ffffffffff1f0000000000000000000000006401
t= 149.49 439700330003ffffffffff1f0000000000000000000000001b01
t= 149.83 439700330003ffffffffff1f0000000000000000000000001601
t= 151.28 439700330004ffffffffff1f0000000000000000000000004600
t= 154.47 43b600330004ffffffffff1f00000000000000000000000046030aff0000ff7f00ffff007fff0000ff0000ff7f00ffff007fff0000ff8b00ff
t= 157.06 439700330004ffffffffff1f0000000000000000000000004601
t= 158.64 43ad0033000affffffffff1f000000000000000000000000004604057800fc00ff50003fff0da77fffd200bf39fb00ff
t= 160.39 43ad0033000affffffffff1f000000000000000000000000014604057800fc00ff50003fff0da77fffd200bf39fb00ff
t= 161.88 43980033000affffffffff1f000000000000000000000000014600
t= 165.48 43980033000affffffffff1f000000000000000000000000014601
t= 167.28 439900330005ffffffffff1f00000000000000000000000000460100
t= 170.05 439900330005ffffffffff1f00000000000000000000000001460100
t= 171.26 439900330005ffffffffff1f00000000000000000000000000460100
t= 172.58 439c00330005ffffffffff1f00000000000000000000000000460a02510079
t= 174.57 43ae00330005ffffffffff1f00000000000000000000000000460104057800fc00ff50003fff0da77fffd200bf39fb00ff
t= 178.04 43830041010f
t= 178.87 438300410164
t= 179.63 438300410052
t= 182.35 438300410064
```
