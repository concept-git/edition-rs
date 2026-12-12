use std::sync::Mutex;

use uuid::Uuid;

/// Kept in-process when `SMTP_URL` is unset. `lettre` is called directly only
/// when that variable is set.
#[derive(Clone, Debug)]
pub struct RecordedMail {
    pub to: String,
    pub subject: String,
    pub body: String,
}

static RECORDED: Mutex<Vec<RecordedMail>> = Mutex::new(Vec::new());

pub fn recorded_mail() -> Vec<RecordedMail> {
    RECORDED.lock().expect("recorded mail").clone()
}

pub async fn deliver_invitation(to: &str, tenant_id: Uuid, token: &str) -> Result<(), String> {
    let base = std::env::var("PUBLIC_BASE_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let base = base.trim_end_matches('/');
    let subject = "Invitation to join a team";
    let body = format!(
        "You are invited to join a team.\n\nAccept the invitation:\n{base}/tenants/{tenant_id}/invitations/{token}/accept\n"
    );
    match std::env::var("SMTP_URL") {
        Ok(url) if !url.trim().is_empty() => send_smtp(&url, to, subject, &body).await,
        _ => {
            RECORDED.lock().expect("recorded mail").push(RecordedMail {
                to: to.to_string(),
                subject: subject.to_string(),
                body,
            });
            Ok(())
        }
    }
}

async fn send_smtp(smtp_url: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    use lettre::AsyncTransport;

    let from = std::env::var("SMTP_FROM").unwrap_or_else(|_| "edition@example.com".into());
    let message = lettre::Message::builder()
        .from(parse_mailbox(&from)?)
        .to(parse_mailbox(to)?)
        .subject(subject)
        .body(body.to_string())
        .map_err(|err| err.to_string())?;
    lettre::AsyncSmtpTransport::<lettre::Tokio1Executor>::from_url(smtp_url)
        .map_err(|err| err.to_string())?
        .build()
        .send(message)
        .await
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn parse_mailbox(value: &str) -> Result<lettre::message::Mailbox, String> {
    value
        .parse()
        .map_err(|err: lettre::address::AddressError| err.to_string())
}
