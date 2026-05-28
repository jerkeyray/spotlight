use axum::{extract::State, routing::get, Json, Router};
use image::{imageops::FilterType, DynamicImage};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env,
    error::Error,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const IDLE_COLOR: (u8, u8, u8) = (24, 24, 32);
const SPOTIFY_TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const SPOTIFY_NOW_PLAYING_URL: &str = "https://api.spotify.com/v1/me/player/currently-playing";

#[derive(Serialize)]
struct NowPlaying {
    title: String,
    artist: String,
    r: u8,
    g: u8,
    b: u8,
}

#[derive(Clone)]
struct AppState {
    spotify: Arc<SpotifyClient>,
}

struct SpotifyClient {
    http: Client,
    client_id: String,
    client_secret: String,
    refresh_token: String,
    token: Mutex<TokenState>,
    album_colors: Mutex<HashMap<String, (u8, u8, u8)>>,
}

#[derive(Default)]
struct TokenState {
    access_token: Option<String>,
    expires_at: Option<Instant>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct SpotifyNowPlaying {
    is_playing: bool,
    item: Option<SpotifyTrack>,
}

#[derive(Deserialize)]
struct SpotifyTrack {
    name: String,
    artists: Vec<SpotifyArtist>,
    album: SpotifyAlbum,
}

#[derive(Deserialize)]
struct SpotifyArtist {
    name: String,
}

#[derive(Deserialize)]
struct SpotifyAlbum {
    images: Vec<SpotifyImage>,
}

#[derive(Deserialize)]
struct SpotifyImage {
    url: String,
    width: Option<u32>,
    height: Option<u32>,
}

enum Playback {
    Active {
        title: String,
        artist: String,
        album_art_url: Option<String>,
    },
    Idle,
}

impl SpotifyClient {
    fn from_env() -> Result<Self, Box<dyn Error + Send + Sync>> {
        Ok(Self {
            http: Client::builder().timeout(Duration::from_secs(8)).build()?,
            client_id: env::var("SPOTIFY_CLIENT_ID")?,
            client_secret: env::var("SPOTIFY_CLIENT_SECRET")?,
            refresh_token: env::var("SPOTIFY_REFRESH_TOKEN")?,
            token: Mutex::new(TokenState::default()),
            album_colors: Mutex::new(HashMap::new()),
        })
    }

    async fn now_playing(&self) -> Result<NowPlaying, Box<dyn Error + Send + Sync>> {
        match self.current_playback().await? {
            Playback::Active {
                title,
                artist,
                album_art_url,
            } => {
                let (r, g, b) = self
                    .album_color(album_art_url.as_deref())
                    .await
                    .unwrap_or(IDLE_COLOR);

                Ok(NowPlaying {
                    title,
                    artist,
                    r,
                    g,
                    b,
                })
            }
            Playback::Idle => Ok(idle_response()),
        }
    }

    async fn current_playback(&self) -> Result<Playback, Box<dyn Error + Send + Sync>> {
        let mut access_token = self.access_token().await?;

        for attempt in 0..2 {
            let response = self
                .http
                .get(SPOTIFY_NOW_PLAYING_URL)
                .bearer_auth(&access_token)
                .send()
                .await?;

            match response.status() {
                StatusCode::OK => {
                    let playing = response.json::<SpotifyNowPlaying>().await?;

                    if !playing.is_playing {
                        return Ok(Playback::Idle);
                    }

                    let Some(track) = playing.item else {
                        return Ok(Playback::Idle);
                    };

                    let artist = track
                        .artists
                        .into_iter()
                        .map(|artist| artist.name)
                        .collect::<Vec<_>>()
                        .join(", ");
                    let album_art_url = largest_album_image(track.album.images);

                    return Ok(Playback::Active {
                        title: track.name,
                        artist: if artist.is_empty() {
                            "Unknown artist".to_string()
                        } else {
                            artist
                        },
                        album_art_url,
                    });
                }
                StatusCode::NO_CONTENT => return Ok(Playback::Idle),
                StatusCode::UNAUTHORIZED if attempt == 0 => {
                    self.clear_access_token().await;
                    access_token = self.access_token().await?;
                }
                status => {
                    let body = response.text().await.unwrap_or_default();
                    return Err(format!("spotify currently-playing failed: {status} {body}").into());
                }
            }
        }

        Err("spotify currently-playing retry failed".into())
    }

    async fn access_token(&self) -> Result<String, Box<dyn Error + Send + Sync>> {
        {
            let token = self.token.lock().await;
            if let (Some(access_token), Some(expires_at)) = (&token.access_token, token.expires_at) {
                if expires_at > Instant::now() + Duration::from_secs(60) {
                    return Ok(access_token.clone());
                }
            }
        }

        let response = self
            .http
            .post(SPOTIFY_TOKEN_URL)
            .basic_auth(&self.client_id, Some(&self.client_secret))
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", self.refresh_token.as_str()),
            ])
            .send()
            .await?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("spotify token refresh failed: {status} {body}").into());
        }

        let token_response = response.json::<TokenResponse>().await?;
        let expires_at = Instant::now() + Duration::from_secs(token_response.expires_in);

        let mut token = self.token.lock().await;
        token.access_token = Some(token_response.access_token.clone());
        token.expires_at = Some(expires_at);

        Ok(token_response.access_token)
    }

    async fn clear_access_token(&self) {
        let mut token = self.token.lock().await;
        token.access_token = None;
        token.expires_at = None;
    }

    async fn album_color(&self, album_art_url: Option<&str>) -> Option<(u8, u8, u8)> {
        let album_art_url = album_art_url?;

        if let Some(color) = self.album_colors.lock().await.get(album_art_url).copied() {
            return Some(color);
        }

        let bytes = self
            .http
            .get(album_art_url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .bytes()
            .await
            .ok()?;
        let image = image::load_from_memory(&bytes).ok()?;
        let color = vibrant_dominant_color(&image)?;

        self.album_colors
            .lock()
            .await
            .insert(album_art_url.to_string(), color);

        Some(color)
    }
}

async fn now_playing(State(state): State<AppState>) -> Json<NowPlaying> {
    match state.spotify.now_playing().await {
        Ok(now_playing) => Json(now_playing),
        Err(error) => {
            eprintln!("now-playing fallback: {error}");
            Json(idle_response())
        }
    }
}

fn idle_response() -> NowPlaying {
    NowPlaying {
        title: "Not playing".to_string(),
        artist: "Spotify".to_string(),
        r: IDLE_COLOR.0,
        g: IDLE_COLOR.1,
        b: IDLE_COLOR.2,
    }
}

fn largest_album_image(images: Vec<SpotifyImage>) -> Option<String> {
    images
        .into_iter()
        .max_by_key(|image| image.width.unwrap_or(0) * image.height.unwrap_or(0))
        .map(|image| image.url)
}

fn vibrant_dominant_color(image: &DynamicImage) -> Option<(u8, u8, u8)> {
    let thumbnail = image.resize_exact(64, 64, FilterType::Triangle).to_rgb8();
    let mut buckets: HashMap<(u8, u8, u8), ColorBucket> = HashMap::new();

    for pixel in thumbnail.pixels() {
        let [r, g, b] = pixel.0;

        if !is_interesting(r, g, b) {
            continue;
        }

        let key = (r / 32, g / 32, b / 32);
        let bucket = buckets.entry(key).or_default();
        bucket.count += 1;
        bucket.red += u32::from(r);
        bucket.green += u32::from(g);
        bucket.blue += u32::from(b);
        bucket.score += score_color(r, g, b);
    }

    buckets
        .into_values()
        .max_by_key(|bucket| bucket.dominance_score())
        .map(|bucket| normalize_album_color(bucket.average_color()))
}

fn is_interesting(r: u8, g: u8, b: u8) -> bool {
    let max = i16::from(r.max(g).max(b));
    let min = i16::from(r.min(g).min(b));
    let saturation = max - min;

    if max < 40 {
        return false;
    }

    if max > 235 && saturation < 30 {
        return false;
    }

    saturation >= 35
}

fn score_color(r: u8, g: u8, b: u8) -> i32 {
    let max = i32::from(r.max(g).max(b));
    let min = i32::from(r.min(g).min(b));
    let saturation = max - min;

    let mut score = saturation * 2 + max;

    if i32::from(r) > i32::from(g) + 60 && i32::from(r) > i32::from(b) + 60 {
        score += 60;
    }

    score
}

#[derive(Default)]
struct ColorBucket {
    count: u32,
    red: u32,
    green: u32,
    blue: u32,
    score: i32,
}

impl ColorBucket {
    fn average_color(&self) -> (u8, u8, u8) {
        let count = self.count.max(1);
        (
            (self.red / count) as u8,
            (self.green / count) as u8,
            (self.blue / count) as u8,
        )
    }

    fn dominance_score(&self) -> i32 {
        let average_pixel_score = self.score / self.count.max(1) as i32;

        self.count as i32 * 1000 + average_pixel_score
    }
}

fn normalize_album_color((r, g, b): (u8, u8, u8)) -> (u8, u8, u8) {
    let red = i16::from(r);
    let green = i16::from(g);
    let blue = i16::from(b);

    if red > 140 && green < 80 && blue < 80 && red > green + 60 && red > blue + 60 {
        return (r.clamp(160, 220), 0, 0);
    }

    if red > blue + 35 && green > blue + 15 {
        return (r.clamp(170, 230), g.clamp(90, 180), 0);
    }

    if blue > red + 25 && blue > green + 25 {
        return (0, 0, b.clamp(160, 220));
    }

    if green > red + 25 && green > blue + 25 {
        return (0, g.clamp(140, 220), 0);
    }

    if red > green + 35 && blue > green + 35 {
        return (r.clamp(140, 220), 0, b.clamp(140, 220));
    }

    (r, g, b)
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let state = AppState {
        spotify: Arc::new(SpotifyClient::from_env().expect("failed to initialize spotify client")),
    };

    let app = Router::new()
        .route("/now-playing", get(now_playing))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));

    println!("server running on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind server");

    axum::serve(listener, app)
        .await
        .expect("server crashed");
}

