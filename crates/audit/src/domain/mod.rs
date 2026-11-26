/// A pending export is not a file. An empty body is not a finished file either.
pub fn file_body<'a>(status: &str, body: Option<&'a str>) -> Option<&'a str> {
    match (status, body) {
        ("complete", Some(body)) if !body.is_empty() => Some(body),
        _ => None,
    }
}

/// `token` is this person's user id, or a string whose hash is their email.
pub fn identifier_erased(token: &str, user_id: &str, email_hash: &str, token_hash: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    token == user_id || (!email_hash.is_empty() && token_hash == email_hash)
}
