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
const unsigned long SCROLL_INTERVAL_MS = 350;


const char* ssid = WIFI_SSID;
const char* password = WIFI_PASSWORD;
const char* serverUrl = SERVER_URL;

unsigned long lastWifiAttemptMs = 0;
unsigned long lastPollMs = 0;
unsigned long lastScrollMs = 0;
int titleScrollIndex = 0;
String currentTitle = "";
String currentArtist = "";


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

String lcdWindow(const String& text, int start) {
    String padded = text + "   ";

    while (padded.length() < LCD_COLUMNS) {
        padded += " ";
    }

    if (padded.length() <= LCD_COLUMNS) {
        return padded;
    }

    String looped = padded + text;
    return looped.substring(start, start + LCD_COLUMNS);
}

void resetTrackDisplay(const char* title, const char* artist) {
    String nextTitle = title;
    String nextArtist = artist;

    if (nextTitle == currentTitle && nextArtist == currentArtist) {
        return;
    }

    currentTitle = nextTitle;
    currentArtist = nextArtist;
    titleScrollIndex = 0;
    lastScrollMs = 0;

    printRow(0, lcdWindow(currentTitle, 0).c_str());
    printRow(1, currentArtist.c_str());
}

void updateTitleScroll() {
    if (currentTitle.length() <= LCD_COLUMNS) {
        return;
    }

    if (millis() - lastScrollMs < SCROLL_INTERVAL_MS) {
        return;
    }

    lastScrollMs = millis();

    String padded = currentTitle + "   ";
    titleScrollIndex = (titleScrollIndex + 1) % padded.length();
    printRow(0, lcdWindow(currentTitle, titleScrollIndex).c_str());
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

    resetTrackDisplay(title, artist);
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

void pollServer() {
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
        currentTitle = "";
        currentArtist = "";
    }

    http.end();
}

void loop() {
    if (WiFi.status() != WL_CONNECTED) {
        showStatus("WiFi offline", "Reconnecting");
        currentTitle = "";
        currentArtist = "";

        if (millis() - lastWifiAttemptMs >= WIFI_RETRY_INTERVAL_MS) {
            connectWifi();
        }

        delay(100);
        return;
    }

    updateTitleScroll();

    if (millis() - lastPollMs >= POLL_INTERVAL_MS) {
        lastPollMs = millis();
        pollServer();
    }

    delay(20);
}
