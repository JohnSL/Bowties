// IOMonitor — USB-to-I/O bridge for layout simulation.
// See README.md for the hardware, the serial protocol, and the spike plan.
//
// Spike 1: board discovery (! READY, HELLO, SCAN).
// Spike 2: input polling, WATCH, and ! IN events.
// Spike 3: DIR and OUT.

#include <Wire.h>

static const char *FW_VERSION = "0.3.0";
static const int PROTO_VERSION = 1;

static const uint8_t FIRST_ADDR = 0x20;
static const uint8_t LAST_ADDR = 0x27;
static const int BOARD_COUNT = LAST_ADDR - FIRST_ADDR + 1;

static const uint32_t POLL_INTERVAL_MS = 10;

// TCA9535 registers. Each is the first of a port 0/port 1 pair; reading two
// bytes from it returns port 0, then port 1.
static const uint8_t REG_INPUT = 0x00;
static const uint8_t REG_OUTPUT = 0x02;
static const uint8_t REG_CONFIG = 0x06;

// Error codes for ERR replies (see README).
static const int ERR_UNKNOWN_COMMAND = 1;
static const int ERR_LINE_TOO_LONG = 2;
static const int ERR_BAD_ARGUMENT = 3;
static const int ERR_NO_RESPONSE = 4;

static const size_t MAX_LINE_LEN = 64;
static char line[MAX_LINE_LEN + 1];
static size_t lineLen = 0;
static bool lineOverflow = false;

// Boards found by the last SCAN, indexed by address - FIRST_ADDR, and the
// input value last reported to the host for each (by SCAN or by ! IN).
static bool present[BOARD_COUNT];
static uint16_t lastIn[BOARD_COUNT];

// Set by WATCH. Off at boot.
static bool watching = false;
static uint32_t lastPollMs = 0;

// Reads a 16-bit register pair. Bit 0 = P00, bit 15 = P17.
static bool readReg16(uint8_t addr, uint8_t reg, uint16_t &value) {
  Wire.beginTransmission(addr);
  Wire.write(reg);
  if (Wire.endTransmission(false) != 0) return false;  // repeated start
  if (Wire.requestFrom(addr, (uint8_t)2) != 2) return false;
  uint8_t lo = Wire.read();
  uint8_t hi = Wire.read();
  value = (uint16_t)lo | ((uint16_t)hi << 8);
  return true;
}

// Writes a 16-bit register pair: port 0 first, then port 1.
static bool writeReg16(uint8_t addr, uint8_t reg, uint16_t value) {
  Wire.beginTransmission(addr);
  Wire.write(reg);
  Wire.write((uint8_t)(value & 0xFF));
  Wire.write((uint8_t)(value >> 8));
  return Wire.endTransmission() == 0;
}

// Parses a hex token of 1 to 4 digits that is no greater than max.
static bool parseHex(const char *text, uint16_t max, uint16_t &value) {
  if (text == nullptr) return false;
  size_t len = strlen(text);
  if (len == 0 || len > 4) return false;
  for (size_t i = 0; i < len; i++) {
    if (!isxdigit((unsigned char)text[i])) return false;
  }
  unsigned long v = strtoul(text, nullptr, 16);
  if (v > max) return false;
  value = (uint16_t)v;
  return true;
}

static void cmdHello() {
  Serial.printf("OK IOMonitor %s proto=%d\n", FW_VERSION, PROTO_VERSION);
}

static void cmdScan() {
  int count = 0;
  for (uint8_t addr = FIRST_ADDR; addr <= LAST_ADDR; addr++) {
    int i = addr - FIRST_ADDR;
    present[i] = false;

    // Address-only write: a device that is present ACKs its address.
    Wire.beginTransmission(addr);
    if (Wire.endTransmission() != 0) continue;

    // A responder that can't return its register pairs isn't a usable
    // TCA9535, so it is left out of the list.
    uint16_t dir, in;
    if (!readReg16(addr, REG_CONFIG, dir)) continue;
    if (!readReg16(addr, REG_INPUT, in)) continue;

    Serial.printf("BOARD %02X dir=%04X in=%04X\n", addr, dir, in);
    present[i] = true;
    lastIn[i] = in;
    count++;
  }
  Serial.printf("OK %d\n", count);
}

// WATCH 1 starts polling the boards from the last SCAN; WATCH 0 stops it.
// Changes are measured against the last value reported to the host, so a
// change made while watching was off is reported on the first poll after
// WATCH 1.
static void cmdWatch(const char *arg) {
  if (arg != nullptr && strcmp(arg, "1") == 0) {
    watching = true;
  } else if (arg != nullptr && strcmp(arg, "0") == 0) {
    watching = false;
  } else {
    Serial.printf("ERR %d expected WATCH 0 or WATCH 1\n", ERR_BAD_ARGUMENT);
    return;
  }
  Serial.printf("OK\n");
}

// DIR <addr> <mask> writes the configuration registers; OUT <addr> <value>
// writes the output registers. Both take any address in range, whether or not
// the last SCAN found a board there.
static void cmdWrite16(const char *name, uint8_t reg) {
  uint16_t addr, value;
  if (!parseHex(strtok(nullptr, " "), 0xFF, addr) || addr < FIRST_ADDR ||
      addr > LAST_ADDR) {
    Serial.printf("ERR %d expected %s <20-27> <hex value>\n", ERR_BAD_ARGUMENT,
                  name);
    return;
  }
  if (!parseHex(strtok(nullptr, " "), 0xFFFF, value)) {
    Serial.printf("ERR %d expected %s <20-27> <hex value>\n", ERR_BAD_ARGUMENT,
                  name);
    return;
  }
  if (!writeReg16((uint8_t)addr, reg, value)) {
    Serial.printf("ERR %d no response from %02X\n", ERR_NO_RESPONSE, addr);
    return;
  }
  Serial.printf("OK\n");
}

// Reads the inputs of each board from the last SCAN and reports any change.
// A board that doesn't answer is skipped silently; SCAN again rebuilds the
// list.
static void pollInputs() {
  for (int i = 0; i < BOARD_COUNT; i++) {
    if (!present[i]) continue;
    uint8_t addr = FIRST_ADDR + i;
    uint16_t in;
    if (!readReg16(addr, REG_INPUT, in)) continue;
    if (in == lastIn[i]) continue;
    lastIn[i] = in;
    Serial.printf("! IN %02X %04X\n", addr, in);
  }
}

static void handleLine(char *text) {
  char *cmd = strtok(text, " ");
  if (cmd == nullptr) return;  // blank line: no reply

  if (strcasecmp(cmd, "HELLO") == 0) {
    cmdHello();
  } else if (strcasecmp(cmd, "SCAN") == 0) {
    cmdScan();
  } else if (strcasecmp(cmd, "WATCH") == 0) {
    cmdWatch(strtok(nullptr, " "));
  } else if (strcasecmp(cmd, "DIR") == 0) {
    cmdWrite16("DIR", REG_CONFIG);
  } else if (strcasecmp(cmd, "OUT") == 0) {
    cmdWrite16("OUT", REG_OUTPUT);
  } else {
    Serial.printf("ERR %d unknown command\n", ERR_UNKNOWN_COMMAND);
  }
}

static void pollSerial() {
  while (Serial.available() > 0) {
    char c = (char)Serial.read();
    if (c == '\r') continue;
    if (c == '\n') {
      if (lineOverflow) {
        Serial.printf("ERR %d line too long\n", ERR_LINE_TOO_LONG);
      } else {
        line[lineLen] = '\0';
        handleLine(line);
      }
      lineLen = 0;
      lineOverflow = false;
    } else if (lineLen < MAX_LINE_LEN) {
      line[lineLen++] = c;
    } else {
      lineOverflow = true;  // keep discarding until the end of the line
    }
  }
}

void setup() {
  // Q_EN switches 3.3 V to the Qwiic connector on this board.
  pinMode(Q_EN, OUTPUT);
  digitalWrite(Q_EN, HIGH);

  Serial.begin(115200);  // USB CDC: the baud rate is ignored
  Wire.begin();          // default pins: SDA 8, SCL 9 (Qwiic)
  Wire.setClock(400000);

  Serial.printf("! READY %s\n", FW_VERSION);
}

void loop() {
  pollSerial();

  uint32_t now = millis();
  if (watching && now - lastPollMs >= POLL_INTERVAL_MS) {
    lastPollMs = now;
    pollInputs();
  }
}
