use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

pub(super) fn moved(to_path: &str) -> Response {
    let location = reader_location(to_path);
    let mut response = StatusCode::MOVED_PERMANENTLY.into_response();
    if let Ok(value) = HeaderValue::from_str(&location) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    response
}

fn reader_location(to_path: &str) -> String {
    let mut location = String::from("/api/content/pages/");
    for (index, segment) in to_path.split('/').enumerate() {
        if index > 0 {
            location.push('/');
        }
        for byte in segment.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    location.push(char::from(byte));
                }
                _ => {
                    const HEX: &[u8; 16] = b"0123456789ABCDEF";
                    location.push('%');
                    location.push(char::from(HEX[(byte >> 4) as usize]));
                    location.push(char::from(HEX[(byte & 0x0f) as usize]));
                }
            }
        }
    }
    location
}
