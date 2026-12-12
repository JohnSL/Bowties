# IOMonitor — USB-to-I/O bridge for layout simulation

## Purpose

IOMonitor is firmware for a SparkFun ESP32-S3 Thing Plus. It connects a desktop
layout simulator to real LCC boards (Signal LCC, Tower LCC, and others), so that
track arrangements and wiring can be tested at a desk without a layout.

The firmware does one job. It is a **thin, stateless bridge**. It reports what the
LCC boards' outputs are doing (signal LEDs, for example) and drives the LCC
boards' inputs (block detection, turnout feedback, buttons) when the desktop app
tells it to. It contains no layout logic. Trains, blocks, and signals all live in
the desktop app.

```
 Desktop simulator  ──USB CDC serial──  ESP32-S3 Thing Plus  ──Qwiic/I²C──  I/O boards (×1..8)  ──wires──  LCC boards
 (layout model,                         (IOMonitor:                         TCA9535, addr 0x20–0x27
  trains, UI)                            scan, poll, report, drive)
```

## Toolchain

- A plain Arduino sketch (`IOMonitor.ino`, in this folder), built and flashed
  with Arduino Maker Workshop in VS Code, on the Espressif `esp32` Arduino core.
  The board settings live in `.vscode/arduino.json`.
- Set the board option **USB CDC On Boot: Enabled**. Without it, `Serial` goes
  to the UART pins instead of the USB-C port.
- Only the core libraries (`Wire`, `Serial`). The TCA9535 has 8 registers, so
  plain `Wire` calls are simpler than pulling in an expander library.
- If the sketch grows, split it into extra `.h`/`.cpp` tabs in the same folder.
  Don't move it to a different build system.

## Hardware

### Host MCU
- SparkFun ESP32-S3 Thing Plus, native USB (USB CDC). The baud rate doesn't matter.
- I²C over the Qwiic connector, using the board's default `Wire` pins (SDA 8,
  SCL 9), at 400 kHz.
- `Q_EN` (GPIO 45) switches 3.3 V to the Qwiic connector. The firmware drives it
  high at boot. If no boards show up, check this first.

### I/O boards (custom)
- Each board has one **TCA9535PWR**: 16 I/O lines in two 8-bit ports. Each line
  can be an input or an output. The lines are 5 V tolerant.
- A DIP switch sets A2..A0, so the address is **0x20–0x27**. That allows at most
  8 boards on one bus. Boards daisy-chain over Qwiic.
- There are two board variants:
  | Variant | Role | TCA9535 direction |
  |---|---|---|
  | **LED-sense** | Turns PWM-driven LED outputs from an LCC board into a steady logic level (on or off, averaged over the PWM cycles) in hardware. | All inputs |
  | **GPIO** | General-purpose lines. Can drive LCC inputs or read LCC outputs. | Set per line by the host |
- Qwiic carries only GND, 3.3 V, SDA, and SCL, so the TCA9535 `INT` line does
  not reach the ESP32. **The firmware polls.**

### TCA9535 register summary
| Reg | Name | Notes |
|---|---|---|
| 0, 1 | Input port 0/1 | Read-only. Shows the current pin level. |
| 2, 3 | Output port 0/1 | Has an effect only on pins configured as outputs. |
| 4, 5 | Polarity inversion | 1 = the input reads inverted. |
| 6, 7 | Configuration | 1 = input (the power-on default), 0 = output. |

## Timing budget

Reading both input registers from one board takes about 50 µs at 400 kHz, so a
full sweep of all 8 boards takes well under 1 ms. The firmware polls every
**10 ms**. A change is reported once it has been stable for **N consecutive
samples** (default 3, about 30 ms). That keeps end-to-end latency far below the
100 ms target and filters glitches when the LED-sense filter crosses its
threshold.

## Design principles

1. **Host is the source of truth.** The firmware keeps no settings in flash. On
   each connection the host scans, then configures.
2. **Report whole ports, not single pins.** Change events carry the full 16-bit
   input state of a board. Events are idempotent, the host diffs them, and a
   lost line can't leave the host out of sync.
3. **Readable protocol.** The client is the desktop app, but the protocol is
   line-based ASCII anyway. That costs nothing, and it means you can test from
   the Arduino Serial Monitor and read captured logs by eye.
4. **Replies are separate from events.** Every command gets exactly one final
   `OK` or `ERR` line. Unsolicited lines start with `!`.
5. **YAGNI.** This is a personal tool. Getting it working comes before making
   it robust. A feature goes in once a real need shows up, not before. Ideas
   that are not needed yet go under
   [Candidates for later spikes](#candidates-for-later-spikes).

## Serial protocol (draft v1)

Lines are terminated by `\n` (`\r` is ignored). Tokens are separated by spaces.
Addresses are hex (`20`–`27`). 16-bit values are 4 hex digits: bit 0 = P00 and
bit 15 = P17.

### Host → device
| Command | Meaning |
|---|---|
| `HELLO` | Handshake. Replies with `OK IOMonitor <fw-version> proto=1`. |
| `SCAN` | Probe 0x20–0x27. Sends one `BOARD` line per board found, then `OK <count>`. |
| `DIR <addr> <mask>` | Set direction. 1 = input, 0 = output, as in the TCA9535 register. |
| `OUT <addr> <value>` | Write all 16 output bits. The host keeps track of what it last wrote. |

### Device → host
| Line | Meaning |
|---|---|
| `OK [info]` / `ERR <code> <text>` | Final reply to a command. |
| `BOARD <addr> dir=<mask> in=<value>` | One per board, in reply to `SCAN`. This is also how the host reads the current inputs. |
| `! READY <fw-version>` | Sent after boot or reset. |
| `! IN <addr> <value>` | The inputs on a board changed and are stable. Always sent; there is no on/off switch. |

Event lines can appear between the lines of a reply. The host tells them apart
by the leading `!`. Command names are not case-sensitive. A blank line gets no
reply.

### Error codes
| Code | Meaning |
|---|---|
| 1 | Unknown command. This includes commands from later spikes that aren't implemented yet. |
| 2 | Line too long. The limit is 64 characters. |

### Example session
```
> HELLO
< OK IOMonitor 0.1.0 proto=1
> SCAN
< BOARD 20 dir=FFFF in=0000
< BOARD 21 dir=FFFF in=0004
< OK 2
> DIR 21 00FF
< OK
< ! IN 20 0001
```

## Spikes

### Spike 1: board discovery (implemented, not yet tested on hardware)
- Start I²C and USB CDC, and print `! READY` at boot.
- Implement `HELLO` and `SCAN`. `SCAN` probes 0x20–0x27 with an address-only
  write and reports the boards that answer.
- **Done when:** with 0, 1, and 2 boards attached at different DIP settings,
  `SCAN` lists exactly the addresses present. Unplugging a board and scanning
  again drops that board.
- Stretch goal: confirm that a responder really is a TCA9535 by reading
  registers 6 and 7 (configuration). After power-on they should read `FF FF`.
  - As implemented: `SCAN` reads the configuration and input registers of each
    responder and reports them as `dir=` and `in=`. A fresh TCA9535 shows
    `dir=FFFF`. A responder whose registers can't be read is left out of the
    list.

### Planned spikes
2. Input polling, debounce, and `! IN` events. Test with an LED-sense board on a Signal LCC.
3. `DIR` and `OUT`. Test by driving a Tower LCC input from a GPIO board.
4. Desktop-side client in the simulator: find the port with `HELLO`, `SCAN`,
   configure, and consume `! IN` events.

### Candidates for later spikes
These are left out under YAGNI. Each one comes back only when a real need
shows up.
| Candidate | When it would be needed |
|---|---|
| `SET <addr> <pin> <0\|1>` (write one pin) | If tracking the full output word on the host gets awkward. |
| `READ <addr>` (read one board's inputs) | If running `SCAN` again to resync turns out to be too heavy or too slow. |
| `WATCH <0\|1>` (turn events on or off) | If unsolicited events get in the way, for example during manual testing. |
| Hot-plug events (`! LOST` / `! FOUND`) and I²C bus-error recovery | If boards get unplugged or the bus hangs often enough that running `SCAN` again is a nuisance. |
| Request IDs echoed in replies | If the host starts timing out on commands and a late reply gets mistaken for the next one. |
| Event sequence numbers | If events actually go missing, for example when the USB transmit buffer fills up. |
| Device timestamps on events | If latency has to be measured against the 100 ms target. |
| Protocol conformance tests | If the protocol grows enough that regressions start to happen. |

## Open questions
1. **Board-type identification.** A TCA9535 can't tell you which variant it is
   mounted on. The options are: (a) the host says so in its configuration,
   (b) a strap on one I/O pin, at the cost of one line, or (c) a small I²C
   EEPROM on each board. Option (a) is enough for now.
2. **Safe state on disconnect.** When the USB port closes or the host goes
   quiet, should the outputs keep their last value or return to all inputs
   (high-Z)? High-Z is the safer default.
3. **Active level.** On the LED-sense board, does "LED on" read 1 or 0? It could
   be normalized with the polarity register, or left to the host.
4. **Other I²C devices.** Other parts use 0x20–0x27 too (PCF8574, MCP23017).
   They won't be on this bus, but the stretch check in Spike 1 would catch one.
5. **Polling rate on the host's side.** Should the host be able to change the
   poll interval and debounce count, or are fixed values enough?
