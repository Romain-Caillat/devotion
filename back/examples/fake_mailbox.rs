//! Development helper (capture/sync-mailboxes): a fake IMAP mailbox on
//! 127.0.0.1, over TLS, with demo mails in its inbox and sent folder, so
//! the Mails screens can be tried without a real mailbox.
//!
//!     cargo run -p devotion_back --example fake_mailbox -- \
//!         [--port 1993] [--dir <dir>] [--drip <seconds>]
//!
//! It prints what to type in Settings › Mails and the two settings the
//! backend needs (`DEVOTION_MAILBOXES_ALLOW_PRIVATE=true` and
//! `DEVOTION_MAILBOXES_DEV_CA_FILE=<dir>/fake-mailbox-ca.pem`, read at
//! the backend's start). The certificate is kept in `<dir>` (default:
//! the system temp directory), so restarting the fake keeps the same
//! authority. `--drip 60` delivers a new inbox mail every minute.
//! Examples are never part of a release build or the Docker image.

use std::path::PathBuf;
use std::time::Duration;

use chrono::Utc;
use devotion_back::services::mail::fake::{self, FakeMailbox, Identity};

const USERNAME: &str = "demo@devotion.test";
/// A test value for this fake only.
const PASSWORD: &str = "devotion-demo-password";

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn ago(days: i64, hours: i64) -> chrono::DateTime<Utc> {
    Utc::now() - chrono::Duration::days(days) - chrono::Duration::hours(hours)
}

/// Built like a real newsletter: a style sheet in the body, preview text
/// padded with invisible characters, layout tables with spacer cells.
fn html_newsletter(at: chrono::DateTime<Utc>) -> Vec<u8> {
    let padding = "&zwnj;&nbsp;".repeat(60);
    format!(
        "From: La Gazette <news@gazette.example>\r\nTo: {USERNAME}\r\n\
         Subject: Les nouvelles de la semaine\r\nDate: {}\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n\
         <html><head><style>h1{{color:#c00}}</style></head><body>\
         <style type=\"text/css\">@media only screen and (max-width:600px){{.col{{width:100%!important}}}}</style>\
         <div style=\"display:none;max-height:0;overflow:hidden\">Le march&eacute; de No&euml;l, \
         la f&ecirc;te du quartier {padding}</div>\
         <table width=\"600\" class=\"col\"><tr><td height=\"20\">&nbsp;</td></tr>\
         <tr><td><h1>Cette semaine</h1><p>Le march&eacute; de No&euml;l ouvre <b>samedi</b>.</p></td></tr>\
         <tr><td height=\"20\">&nbsp;</td></tr><tr><td>&nbsp;</td></tr>\
         <tr><td><p>Lire la suite sur le site.<br class=\"hide\">\
         <a href=\"https://gazette.example/desinscription\">Se d&eacute;sinscrire</a></p></td></tr></table>\
         <img src=\"https://tracker.gazette.example/open.gif?id=42\" width=\"1\" height=\"1\">\
         </body></html>\r\n",
        at.to_rfc2822()
    )
    .into_bytes()
}

fn latin1_mail(at: chrono::DateTime<Utc>) -> Vec<u8> {
    let mut raw = format!(
        "From: Paul Durand <paul@example.org>\r\nTo: {USERNAME}\r\n\
         Subject: =?ISO-8859-1?Q?=C7a_marche_pour_samedi?=\r\nDate: {}\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: 8bit\r\n\r\n",
        at.to_rfc2822()
    )
    .into_bytes();
    // "Ça marche, à samedi ! Je prends le gâteau." in ISO-8859-1.
    raw.extend_from_slice(b"\xc7a marche, \xe0 samedi ! Je prends le g\xe2teau.\r\n");
    raw
}

fn seed(fake: &FakeMailbox) {
    let old = ago(800, 0);
    fake.deliver(
        "INBOX",
        fake::message(
            "Ancien <old@example.org>",
            USERNAME,
            "Trop ancien pour la copie",
            old,
            "Ce mail a plus de douze mois : il n'est pas copié.",
        ),
        old,
    );
    let at = ago(5, 0);
    fake.deliver(
        "INBOX",
        fake::message_with_attachment(
            "EDF <facturation@edf.example>",
            USERNAME,
            "Votre facture de septembre",
            at,
            "Bonjour,\r\n\r\nVotre facture de septembre est disponible : 84,20 EUR, prélevés le 15.\r\n\r\nCordialement,\r\nLe service client",
            "facture-septembre.pdf",
            30 * 1024,
        ),
        at,
    );
    let at = ago(3, 2);
    fake.deliver(
        "INBOX",
        fake::message(
            "Cabinet du Dr Martin <contact@dentiste.example>",
            USERNAME,
            "Rendez-vous chez le dentiste",
            at,
            "Bonjour,\r\n\r\nNous vous confirmons votre rendez-vous le mardi 13 octobre à 10 h.\r\nMerci de prévenir 48 h à l'avance en cas d'empêchement.",
        ),
        at,
    );
    let at = ago(2, 4);
    fake.deliver("INBOX", html_newsletter(at), at);
    let at = ago(1, 3);
    fake.deliver(
        "INBOX",
        fake::message_with_attachment(
            "Ma Banque <noreply@banque.example>",
            USERNAME,
            "Votre relevé de compte",
            at,
            "Votre relevé de compte de septembre est joint à ce message.",
            "releve-septembre.pdf",
            400 * 1024,
        ),
        at,
    );
    let at = ago(0, 6);
    fake.deliver("INBOX", latin1_mail(at), at);

    let at = ago(2, 0);
    fake.deliver(
        "Sent",
        fake::message(
            USERNAME,
            "Cabinet du Dr Martin <contact@dentiste.example>",
            "Re: Rendez-vous chez le dentiste",
            at,
            "Bonjour, c'est noté pour mardi 10 h. Merci.",
        ),
        at,
    );
    let at = ago(1, 0);
    fake.deliver(
        "Sent",
        fake::message_with_attachment(
            USERNAME,
            "Paul Durand <paul@example.org>",
            "Photos du week-end",
            at,
            "Voici les photos !",
            "photos.zip",
            12 * 1024,
        ),
        at,
    );
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port: u16 = arg(&args, "--port")
        .map(|p| p.parse())
        .transpose()?
        .unwrap_or(1993);
    let dir = arg(&args, "--dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("devotion-fake-mailbox"));
    let drip: Option<u64> = arg(&args, "--drip").map(|s| s.parse()).transpose()?;

    let identity = match Identity::load(&dir) {
        Some(identity) => identity,
        None => {
            let identity = Identity::generate();
            identity.save(&dir)?;
            identity
        }
    };
    let ca_file = dir.join("fake-mailbox-ca.pem");
    let fake = FakeMailbox::start_with(
        format!("127.0.0.1:{port}").parse()?,
        USERNAME,
        PASSWORD,
        &identity,
    )
    .await?;
    seed(&fake);

    println!("Fake mailbox listening on 127.0.0.1:{}", fake.port());
    println!();
    println!("Start the backend with:");
    println!("  DEVOTION_MAILBOXES_ALLOW_PRIVATE=true");
    println!("  DEVOTION_MAILBOXES_DEV_CA_FILE={}", ca_file.display());
    println!();
    println!("Then in Settings › Mails:");
    println!("  address   {USERNAME}");
    println!("  server    127.0.0.1 (or localhost), port {}", fake.port());
    println!("  user      {USERNAME}");
    println!("  password  {PASSWORD}");
    if let Some(seconds) = drip {
        println!();
        println!("A new inbox mail arrives every {seconds} s.");
    }

    let mut n = 0u32;
    loop {
        match drip {
            Some(seconds) => {
                tokio::time::sleep(Duration::from_secs(seconds.max(1))).await;
                n += 1;
                let now = Utc::now();
                fake.deliver(
                    "INBOX",
                    fake::message(
                        "Devotion <robot@devotion.test>",
                        USERNAME,
                        &format!("Nouveau message n°{n}"),
                        now,
                        &format!("Ce message est arrivé à {}.", now.format("%H:%M:%S")),
                    ),
                    now,
                );
                println!("delivered new mail #{n}");
            }
            None => tokio::time::sleep(Duration::from_secs(3600)).await,
        }
    }
}
