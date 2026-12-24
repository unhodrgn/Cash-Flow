//! Pure transactional email templates (decision 0014). Never embeds `display_name` so
//! user-supplied strings cannot inject phishing text or markup into outgoing mail.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailMessage {
    pub subject: String,
    pub text: String,
    pub html: String,
}

fn build_html(title: &str, body: &str, cta: &str, url: &str, footer: &str) -> String {
    format!(
        r#"<!doctype html><html><body style="font-family:sans-serif;line-height:1.5;color:#111"><h2>{title}</h2><p>{body}</p><p><a href="{url}" style="display:inline-block;padding:10px 16px;background:#111;color:#fff;text-decoration:none;border-radius:6px">{cta}</a></p><p style="font-size:12px;color:#555">{url}</p><p style="font-size:12px;color:#555">{footer}</p></body></html>"#
    )
}

/// Verification email valid for 24 hours; link always uses `frontend_origin`.
pub fn verify_email_message(locale: &str, frontend_origin: &str, token: &str) -> EmailMessage {
    let url = format!("{frontend_origin}/verify-email?token={token}");
    let (subject, body, cta, footer) = match locale {
        "vi" => (
            "Xác minh email Cash Flow",
            "Nhấn nút bên dưới để xác minh địa chỉ email của bạn. Liên kết có hiệu lực trong 24 giờ.",
            "Xác minh email",
            "Nếu bạn không tạo tài khoản này, hãy bỏ qua email.",
        ),
        "ko" => (
            "Cash Flow 이메일 인증",
            "아래 버튼을 눌러 이메일 주소를 인증해 주세요. 이 링크는 24시간 동안 유효합니다.",
            "이메일 인증하기",
            "본인이 가입하지 않았다면 이 이메일을 무시해 주세요.",
        ),
        "zh" => (
            "验证你的 Cash Flow 邮箱",
            "请点击下方按钮验证你的邮箱地址。此链接 24 小时内有效。",
            "验证邮箱",
            "如果这不是你的操作，请忽略此邮件。",
        ),
        _ => (
            "Verify your Cash Flow email",
            "Click the button below to verify your email address. This link expires in 24 hours.",
            "Verify email",
            "If you did not create this account, you can safely ignore this email.",
        ),
    };
    EmailMessage {
        subject: subject.into(),
        text: format!("{body}\n\n{url}\n\n{footer}"),
        html: build_html(subject, body, cta, &url, footer),
    }
}

/// Password-reset email valid for 30 minutes; link always uses `frontend_origin`.
pub fn reset_password_message(locale: &str, frontend_origin: &str, token: &str) -> EmailMessage {
    let url = format!("{frontend_origin}/reset-password?token={token}");
    let (subject, body, cta, footer) = match locale {
        "vi" => (
            "Đặt lại mật khẩu Cash Flow",
            "Nhấn nút bên dưới để đặt mật khẩu mới. Liên kết có hiệu lực trong 30 phút.",
            "Đặt lại mật khẩu",
            "Nếu bạn không yêu cầu đặt lại mật khẩu, hãy bỏ qua email này.",
        ),
        "ko" => (
            "Cash Flow 비밀번호 재설정",
            "아래 버튼을 눌러 새 비밀번호를 설정해 주세요. 이 링크는 30분 동안 유효합니다.",
            "비밀번호 재설정",
            "본인이 요청하지 않았다면 이 이메일을 무시해 주세요.",
        ),
        "zh" => (
            "重置 Cash Flow 密码",
            "请点击下方按钮设置新密码。此链接 30 分钟内有效。",
            "重置密码",
            "如果这不是你的请求，请忽略此邮件。",
        ),
        _ => (
            "Reset your Cash Flow password",
            "Click the button below to choose a new password. This link expires in 30 minutes.",
            "Reset password",
            "If you did not request a password reset, you can safely ignore this email.",
        ),
    };
    EmailMessage {
        subject: subject.into(),
        text: format!("{body}\n\n{url}\n\n{footer}"),
        html: build_html(subject, body, cta, &url, footer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_and_reset_messages_support_four_locales_and_fallback() {
        let origin = "https://app.example.com";
        let token = "abc123";
        for locale in ["vi", "ko", "zh", "en", "fr"] {
            let verify = verify_email_message(locale, origin, token);
            assert!(!verify.subject.is_empty());
            assert!(
                verify
                    .text
                    .contains("https://app.example.com/verify-email?token=abc123")
            );
            assert!(
                verify
                    .html
                    .contains("https://app.example.com/verify-email?token=abc123")
            );

            let reset = reset_password_message(locale, origin, token);
            assert!(!reset.subject.is_empty());
            assert!(
                reset
                    .text
                    .contains("https://app.example.com/reset-password?token=abc123")
            );
            assert!(
                reset
                    .html
                    .contains("https://app.example.com/reset-password?token=abc123")
            );
        }
        assert_eq!(
            verify_email_message("fr", origin, token),
            verify_email_message("en", origin, token)
        );
        assert_eq!(
            reset_password_message("fr", origin, token),
            reset_password_message("en", origin, token)
        );
    }
}
