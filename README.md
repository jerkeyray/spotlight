<h1 align="center">Spotlight</h1>

<p align="center">
  <strong>Spotify-powered RGB desk lamp with an ESP32 and Rust server.</strong>
</p>

<p align="center">
  <img
    src="https://github.com/user-attachments/assets/92dda405-cca9-4377-b5a0-76f8ace3be5b"
    alt="Spotlight desk lamp"
    width="720"
  />
</p>

The Rust server reads your currently playing Spotify track, picks a dominant album-art color, and exposes:

```text
GET /now-playing
```

The ESP32 polls that endpoint, displays track/artist on the LCD, and sets the RGB LED.

## Setup

Firmware config:

```bash
cp include/config.example.h include/config.h
```

Edit `include/config.h` with Wi-Fi credentials and your server machine LAN IP:

```cpp
#define SERVER_URL "http://192.168.x.x:3000/now-playing"
```

Server config goes in `server/.env`:

```env
SPOTIFY_CLIENT_ID=...
SPOTIFY_CLIENT_SECRET=...
SPOTIFY_REFRESH_TOKEN=...
```

## Run

Start server:

```bash
cd server
cargo run
```

Upload firmware:

```bash
pio run --target upload
```

## Pins

```text
LCD SDA -> GPIO 21
LCD SCL -> GPIO 22
Red     -> GPIO 25
Green   -> GPIO 26
Blue    -> GPIO 27
```

Use resistors for RGB LED channels.
