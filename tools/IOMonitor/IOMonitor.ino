// IOMonitor — USB-to-I/O bridge for layout simulation.
// See README.md for the hardware, the serial protocol, and the spike plan.
//
// Spike 1: board discovery. Implements ! READY, HELLO, and SCAN.

#include <Wire.h>

static const char *FW_VERSION = "0.1.0";
static const int PROTO_VERSION = 1;

static const uint8_t FIRST_ADDR = 0x20;
static const uint8_t LAST_ADDR = 0x27;

// TCA9535 registers. Each is the first of a port 0/port 1 pair; reading two
// bytes from it returns port 0, then port 1.
static const uint8_t REG_INPUT = 0x00;
static const uint8_t REG_CONFIG = 0x06;

// Error codes for ERR replies (see README).
static const int ERR_UNKNOWN_COMMAND = 1;
static const int ERR_LINE_TOO_LONG = 2;

static const size_t MAX_LINE_LEN = 64;
static char line[MAX_LINE_LEN + 1];
static size_t lineLen = 0;
static bool lineOverflow = false;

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

static void cmdHello() {
  Serial.printf("OK IOMonitor %s proto=%d\n", FW_VERSION, PROTO_VERSION);
}

static void cmdScan() {
  int count = 0;
  for (uint8_t addr = FIRST_ADDR; addr <= LAST_ADDR; addr++) {
    // Address-only write: a device that is present ACKs its address.
    Wire.beginTransmission(addr);
    if (Wire.endTransmission() != 0) continue;

    // A responder that can't return its register pairs isn't a usable
    // TCA9535, so it is left out of the list.
    uint16_t dir, in;
    if (!readReg16(addr, REG_CONFIG, dir)) continue;
    if (!readReg16(addr, REG_INPUT, in)) continue;

    Serial.printf("BOARD %02X dir=%04X in=%04X\n", addr, dir, in);
    count++;
  }
  Serial.printf("OK %d\n", count);
}

static void handleLine(char *text) {
  char *cmd = strtok(text, " ");
  if (cmd == nullptr) return;  // blank line: no reply

  if (strcasecmp(cmd, "HELLO") == 0) {
    cmdHello();
  } else if (strcasecmp(cmd, "SCAN") == 0) {
    cmdScan();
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
}
