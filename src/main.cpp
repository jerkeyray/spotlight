#include <Arduino.h>
#include <Wire.h>
#include <WiFi.h>
#include <HTTPClient.h>
#include <ArduinoJson.h>
#include <LiquidCrystal_I2C.h>

#if __has_include("config.h")
#include "config.h"
#else
#error "Missing include/config.h. Copy include/config.example.h to include/config.h and set WIFI_SSID, WIFI_PASSWORD, and SERVER_URL."
#endif

LiquidCrystal_I2C lcd(0x27, 16, 2);

const int LCD_COLUMNS = 16;

const int RED_PIN = 25;
const int GREEN_PIN = 26;
const int BLUE_PIN = 27;

const int RED_CHANNEL = 0;
const int GREEN_CHANNEL = 1;
const int BLUE_CHANNEL = 2;

const int PWM_FREQ = 5000;
const int PWM_RESOLUTION = 8;

const unsigned long WIFI_CONNECT_TIMEOUT_MS = 15000;
const unsigned long WIFI_RETRY_INTERVAL_MS = 10000;
const unsigned long POLL_INTERVAL_MS = 5000;
const unsigned long HTTP_TIMEOUT_MS = 3000;

const char* ssid = WIFI_SSID;
const char* password = WIFI_PASSWORD;
const char* serverUrl = SERVER_URL;

unsigned long lastWifiAttemptMs = 0;

void printRow(int row, const char* text) {
    lcd.setCursor(0, row);
    for (int i = 0; i < LCD_COLUMNS; i++) {
        lcd.print(' ');
    }
    lcd.setCursor(0, row);
    lcd.print(text);
}

void showStatus(const char* line1, const char* line2) {
    printRow(0, line1);
    printRow(1, line2);
}

void setColor(int r, int g, int b) {
    ledcWrite(RED_CHANNEL, constrain(r, 0, 255));
    ledcWrite(GREEN_CHANNEL, constrain(g, 0, 255));
    ledcWrite(BLUE_CHANNEL, constrain(b, 0, 255));
}

bool connectWifi() {
    lastWifiAttemptMs = millis();

    WiFi.disconnect(true);
    delay(100);
    WiFi.begin(ssid, password);

    showStatus("Connecting...", ssid);

    unsigned long startedAt = millis();
    while (WiFi.status() != WL_CONNECTED && millis() - startedAt < WIFI_CONNECT_TIMEOUT_MS) {
        delay(500);
    }

    if (WiFi.status() != WL_CONNECTED) {
        showStatus("WiFi failed", "Retrying soon");
        return false;
    }

    showStatus("WiFi Connected", WiFi.localIP().toString().c_str());
    delay(1000);
    return true;
}

void updateDisplayFromPayload(const String& payload) {
    JsonDocument doc;
    DeserializationError error = deserializeJson(doc, payload);

    if (error) {
        Serial.print("JSON parse failed: ");
        Serial.println(error.c_str());
        showStatus("Bad response", "Invalid JSON");
        return;
    }

    const char* title = doc["title"] | "No title";
    const char* artist = doc["artist"] | "No artist";
    int r = doc["r"] | 0;
    int g = doc["g"] | 0;
    int b = doc["b"] | 0;

    showStatus(title, artist);
    setColor(r, g, b);
}

void setup() {
    Serial.begin(115200);

    Wire.begin(21, 22);

    lcd.init();
    lcd.backlight();

    ledcSetup(RED_CHANNEL, PWM_FREQ, PWM_RESOLUTION);
    ledcSetup(GREEN_CHANNEL, PWM_FREQ, PWM_RESOLUTION);
    ledcSetup(BLUE_CHANNEL, PWM_FREQ, PWM_RESOLUTION);

    ledcAttachPin(RED_PIN, RED_CHANNEL);
    ledcAttachPin(GREEN_PIN, GREEN_CHANNEL);
    ledcAttachPin(BLUE_PIN, BLUE_CHANNEL);

    connectWifi();
}

void loop() {
    if (WiFi.status() != WL_CONNECTED) {
        showStatus("WiFi offline", "Reconnecting");
        if (millis() - lastWifiAttemptMs >= WIFI_RETRY_INTERVAL_MS) {
            connectWifi();
        }
        delay(POLL_INTERVAL_MS);
        return;
    }

    HTTPClient http;
    http.setTimeout(HTTP_TIMEOUT_MS);
    http.begin(serverUrl);

    int httpCode = http.GET();

    if (httpCode == HTTP_CODE_OK) {
        String payload = http.getString();
        Serial.println(payload);
        updateDisplayFromPayload(payload);
    } else {
        Serial.print("HTTP request failed: ");
        Serial.println(httpCode);
        showStatus("Server error", "Check endpoint");
    }

    http.end();

    delay(POLL_INTERVAL_MS);
}
