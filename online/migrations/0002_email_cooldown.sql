CREATE TABLE email_cooldown (
    recipient_key TEXT PRIMARY KEY NOT NULL,
    sent_at INTEGER NOT NULL
);
CREATE INDEX cooldown_expiry ON email_cooldown (sent_at);
