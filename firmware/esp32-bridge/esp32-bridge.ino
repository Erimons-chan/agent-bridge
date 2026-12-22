// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22
//
// agent-bridge dongle firmware skeleton (ESP32-C3 / ESP32-S3, Arduino core).
// Host protocol (USB serial 115200, line-based):
//   CODE <pairing-code>\n  -> update BLE characteristic, start advertising,
//                             (optional) write NFC NDEF tag
//   META <json>\n          -> update meta characteristic (ip/port from host)
//   STOP\n                 -> stop advertising, clear code
//
// Build: PlatformIO (see platformio.ini) or Arduino IDE with ESP32 core.
// NFC: define ENABLE_NFC and wire PN532 via I2C (SDA=6, SCL=7 on C3).

#include <BLEDevice.h>
#include <BLEUtils.h>
#include <BLEServer.h>
#include <mbedtls/sha256.h>

#ifdef ENABLE_NFC
#include <Wire.h>
#include <Adafruit_PN532.h>
Adafruit_PN532 nfc(6, 7); // IRQ, RESET pins (adjust for your board)
#endif

#define SERVICE_UUID "7e400001-b5a3-f393-e0a9-e50e24dcca9e"
#define CODE_UUID    "7e400002-b5a3-f393-e0a9-e50e24dcca9e"
#define META_UUID    "7e400003-b5a3-f393-e0a9-e50e24dcca9e"

BLECharacteristic *codeChar;
BLECharacteristic *metaChar;
BLEAdvertising *advertising;
String currentCode = "";

// First 4 bytes of SHA-256("agent-bridge-code-v1:" + code), hex — same
// fingerprint the software layer broadcasts. Never advertise the code itself.
String fingerprint4(const String &code) {
  uint8_t hash[32];
  String input = "agent-bridge-code-v1:" + code;
  mbedtls_sha256((const uint8_t *)input.c_str(), input.length(), hash, 0);
  char hex[9];
  for (int i = 0; i < 4; i++) sprintf(hex + i * 2, "%02x", hash[i]);
  return String(hex);
}

void startAdvertising(const String &fp) {
  BLEAdvertisementData adv;
  adv.setName("agent-bridge");
  // Manufacturer data: 0xFFFF (test ID) + fingerprint prefix
  String mfg;
  mfg += (char)0xFF; mfg += (char)0xFF;
  for (int i = 0; i < fp.length(); i += 2) {
    mfg += (char)strtol(fp.substring(i, i + 2).c_str(), nullptr, 16);
  }
  adv.setManufacturerData(mfg);
  advertising->setAdvertisementData(adv);
  advertising->start();
}

#ifdef ENABLE_NFC
// Minimal NDEF Text record ("en" + code), TLV-wrapped for Type 2 tags.
void writeNfcTag(const String &code) {
  uint8_t record[64];
  size_t payloadLen = 3 + code.length(); // status byte + "en" + text
  size_t recLen = 7 + code.length(); // hdr, typeLen, payloadLen, 'T', status+"en"+text
  size_t i = 0;
  record[i++] = 0x03;                    // NDEF message TLV
  record[i++] = recLen;
  record[i++] = 0xD1;                    // MB|ME|SR|TNF=well-known
  record[i++] = 0x01;                    // type length
  record[i++] = payloadLen;
  record[i++] = 'T';
  record[i++] = 0x02;                    // status: UTF-8, lang len 2
  record[i++] = 'e'; record[i++] = 'n';
  memcpy(record + i, code.c_str(), code.length()); i += code.length();
  record[i++] = 0xFE;                    // terminator TLV
  for (size_t page = 4; (page - 4) * 4 < i; page++) {
    uint8_t block[4] = {0, 0, 0, 0};
    size_t off = (page - 4) * 4;
    for (int j = 0; j < 4 && off + j < i; j++) block[j] = record[off + j];
    if (!nfc.ntag2xx_WritePage(page, block)) { Serial.println("NFC write fail"); return; }
  }
  Serial.println("NFC tag written");
}
#endif

void setup() {
  Serial.begin(115200);
  BLEDevice::init("agent-bridge");
  BLEServer *server = BLEDevice::createServer();
  BLEService *service = server->createService(SERVICE_UUID);
  codeChar = service->createCharacteristic(CODE_UUID, BLECharacteristic::PROPERTY_READ);
  metaChar = service->createCharacteristic(META_UUID, BLECharacteristic::PROPERTY_READ);
  codeChar->setValue("");
  metaChar->setValue("{}");
  service->start();
  advertising = BLEDevice::getAdvertising();
  advertising->addServiceUUID(SERVICE_UUID);
#ifdef ENABLE_NFC
  Wire.begin(6, 7);
  nfc.begin();
  nfc.SAMConfig();
#endif
  Serial.println("READY");
}

void loop() {
  if (!Serial.available()) return;
  String line = Serial.readStringUntil('\n');
  line.trim();
  if (line.startsWith("CODE ")) {
    currentCode = line.substring(5);
    codeChar->setValue(currentCode.c_str());
    startAdvertising(fingerprint4(currentCode));
#ifdef ENABLE_NFC
    writeNfcTag(currentCode);
#endif
    Serial.println("OK");
  } else if (line.startsWith("META ")) {
    metaChar->setValue(line.substring(5).c_str());
    Serial.println("OK");
  } else if (line == "STOP") {
    advertising->stop();
    currentCode = "";
    codeChar->setValue("");
    Serial.println("OK");
  }
}