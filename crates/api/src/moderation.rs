//! The moderation dashboard: review reports, close them, ban and unban players.
//!
//! Every handler takes a `Moderator`, so only accounts with `users.is_moderator` get in. That flag
//! is set by hand in the database, never through the API.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Deserialize;
use sqlx::FromRow;
use tomo_shared::{
    ChatMessage, ModAction, ModReport, ModReportDetail, ModUser, ResolveReportRequest,
    MAX_MOD_NOTE, REPORT_STATUSES,
};
use uuid::Uuid;

use crate::{auth::Moderator, error::ApiError, AppState};

/// Most reports one list request returns.
const LIST_LIMIT: i64 = 100;
/// Most chat messages shown as evidence on one report.
const CONVERSATION_LIMIT: i64 = 200;

// Both people on a report, with their profile basics if they made one, plus how many open
// reports the reported player has in total.
macro_rules! report_select {
    () => {
        "SELECT r.id, r.reason, r.details, r.status, r.created_at, r.resolved_at, r.resolution_note,
                ru.id AS r_id, ru.username AS r_username, rp.display_name AS r_display,
                rp.avatar AS r_avatar, rp.avatar_url AS r_avatar_url, rp.hue AS r_hue,
                ru.banned_at IS NOT NULL AS r_banned, ru.ban_reason AS r_ban_reason,
                du.id AS d_id, du.username AS d_username, dp.display_name AS d_display,
                dp.avatar AS d_avatar, dp.avatar_url AS d_avatar_url, dp.hue AS d_hue,
                du.banned_at IS NOT NULL AS d_banned, du.ban_reason AS d_ban_reason,
                (SELECT count(*) FROM reports o
                  WHERE o.reported_id = r.reported_id AND o.status = 'open') AS open_against
         FROM reports r
         JOIN users ru ON ru.id = r.reporter_id
         LEFT JOIN profiles rp ON rp.user_id = ru.id
         JOIN users du ON du.id = r.reported_id
         LEFT JOIN profiles dp ON dp.user_id = du.id "
    };
}

#[derive(FromRow)]
struct ReportRow {
    id: Uuid,
    reason: String,
    details: String,
    status: String,
    created_at: chrono::DateTime<chrono::Utc>,
    resolved_at: Option<chrono::DateTime<chrono::Utc>>,
    resolution_note: String,
    r_id: Uuid,
    r_username: String,
    r_display: Option<String>,
    r_avatar: Option<String>,
    r_avatar_url: Option<String>,
    r_hue: Option<i16>,
    r_banned: bool,
    r_ban_reason: String,
    d_id: Uuid,
    d_username: String,
    d_display: Option<String>,
    d_avatar: Option<String>,
    d_avatar_url: Option<String>,
    d_hue: Option<i16>,
    d_banned: bool,
    d_ban_reason: String,
    open_against: i64,
}

impl From<ReportRow> for ModReport {
    fn from(r: ReportRow) -> Self {
        let hue = |h: Option<i16>| h.unwrap_or(0).clamp(0, 360) as u16;
        ModReport {
            id: r.id,
            reporter: ModUser {
                user_id: r.r_id,
                username: r.r_username,
                display_name: r.r_display,
                avatar: r.r_avatar,
                avatar_url: r.r_avatar_url,
                hue: hue(r.r_hue),
                banned: r.r_banned,
                ban_reason: r.r_ban_reason,
            },
            reported: ModUser {
                user_id: r.d_id,
                username: r.d_username,
                display_name: r.d_display,
                avatar: r.d_avatar,
                avatar_url: r.d_avatar_url,
                hue: hue(r.d_hue),
                banned: r.d_banned,
                ban_reason: r.d_ban_reason,
            },
            reason: r.reason,
            details: r.details,
            status: r.status,
            created_at_ms: r.created_at.timestamp_millis(),
            resolved_at_ms: r.resolved_at.map(|t| t.timestamp_millis()),
            resolution_note: r.resolution_note,
            open_against: r.open_against,
        }
    }
}

/// The status a report ends up in after `action`.
fn closed_status(action: ModAction) -> &'static str {
    match action {
        ModAction::Dismiss => "dismissed",
        ModAction::Resolve | ModAction::Ban => "actioned",
    }
}

/// Trim and check a moderator's note. A ban must say why, because the reason is kept on the account.
fn clean_note(action: ModAction, note: &str) -> Result<String, String> {
    let note = note.trim();
    if note.chars().count() > MAX_MOD_NOTE {
        return Err(format!("Notes must be {MAX_MOD_NOTE} characters or fewer."));
    }
    if action == ModAction::Ban && note.is_empty() {
        return Err("Write down why this player is being banned.".into());
    }
    Ok(note.to_string())
}

#[derive(Deserialize)]
pub struct ListParams {
    status: Option<String>,
}

/// Reports with one status. Open reports put the most-reported players first, oldest report
/// first within that, so the worst problems are at the top. Closed ones are newest first.
pub async fn list(
    State(state): State<AppState>,
    Moderator(_): Moderator,
    Query(params): Query<ListParams>,
) -> Result<Json<Vec<ModReport>>, ApiError> {
    let status = params.status.unwrap_or_else(|| "open".into());
    if !REPORT_STATUSES.contains(&status.as_str()) {
        return Err(ApiError::BadRequest("Unknown report status.".into()));
    }
    let rows = if status == "open" {
        sqlx::query_as::<_, ReportRow>(concat!(
            report_select!(),
            "WHERE r.status = 'open' ORDER BY open_against DESC, r.created_at ASC LIMIT $1"
        ))
        .bind(LIST_LIMIT)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, ReportRow>(concat!(
            report_select!(),
            "WHERE r.status = $1 ORDER BY r.resolved_at DESC NULLS LAST LIMIT $2"
        ))
        .bind(&status)
        .bind(LIST_LIMIT)
        .fetch_all(&state.db)
        .await?
    };
    Ok(Json(rows.into_iter().map(ModReport::from).collect()))
}

/// One report with its evidence: the chat between the two players and earlier reports.
pub async fn detail(
    State(state): State<AppState>,
    Moderator(_): Moderator,
    Path(id): Path<Uuid>,
) -> Result<Json<ModReportDetail>, ApiError> {
    let report: ModReport =
        sqlx::query_as::<_, ReportRow>(concat!(report_select!(), "WHERE r.id = $1"))
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound("That report does not exist."))?
            .into();

    // Reporters are told that moderators can read this conversation when they report.
    let mut conversation =
        sqlx::query_as::<_, (i64, Uuid, Uuid, String, chrono::DateTime<chrono::Utc>)>(
            "SELECT x.id, x.match_id, x.sender_id, x.body, x.created_at
         FROM messages x JOIN matches m ON m.id = x.match_id
         WHERE (m.user_a = $1 AND m.user_b = $2) OR (m.user_a = $2 AND m.user_b = $1)
         ORDER BY x.id DESC LIMIT $3",
        )
        .bind(report.reporter.user_id)
        .bind(report.reported.user_id)
        .bind(CONVERSATION_LIMIT)
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(id, match_id, sender_id, body, at)| ChatMessage {
            id,
            match_id,
            sender_id,
            body,
            created_at_ms: at.timestamp_millis(),
        })
        .collect::<Vec<_>>();
    conversation.reverse();

    let other_reports = sqlx::query_as::<_, ReportRow>(concat!(
        report_select!(),
        "WHERE r.reported_id = $1 AND r.id <> $2 ORDER BY r.created_at DESC LIMIT 50"
    ))
    .bind(report.reported.user_id)
    .bind(id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(ModReport::from)
    .collect();

    Ok(Json(ModReportDetail {
        report,
        conversation,
        other_reports,
    }))
}

/// Close a report. A ban also closes every other open report against the same player.
pub async fn resolve(
    State(state): State<AppState>,
    Moderator(mod_id): Moderator,
    Path(id): Path<Uuid>,
    Json(req): Json<ResolveReportRequest>,
) -> Result<(), ApiError> {
    let note = clean_note(req.action, &req.note).map_err(ApiError::BadRequest)?;

    let mut tx = state.db.begin().await?;
    // Lock the report so two moderators cannot close it at the same time.
    let (reported, status) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT reported_id, status FROM reports WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound("That report does not exist."))?;
    if status != "open" {
        return Err(ApiError::Conflict(
            "Someone already closed this report. Refresh to see what they did.",
        ));
    }

    if req.action == ModAction::Ban {
        if reported == mod_id {
            return Err(ApiError::BadRequest("You cannot ban yourself.".into()));
        }
        let target_is_mod =
            sqlx::query_scalar::<_, bool>("SELECT is_moderator FROM users WHERE id = $1")
                .bind(reported)
                .fetch_one(&mut *tx)
                .await?;
        if target_is_mod {
            return Err(ApiError::Forbidden(
                "Moderators cannot be banned here. Remove their moderator flag first.",
            ));
        }
        sqlx::query(
            "UPDATE users SET banned_at = now(), banned_by = $2, ban_reason = $3
             WHERE id = $1 AND banned_at IS NULL",
        )
        .bind(reported)
        .bind(mod_id)
        .bind(&note)
        .execute(&mut *tx)
        .await?;
        // End every way back in: live sessions and any sign-in that is halfway through.
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(reported)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM login_codes WHERE user_id = $1")
            .bind(reported)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE reports SET status = 'actioned', resolved_at = now(), resolved_by = $2,
                                resolution_note = $3
             WHERE reported_id = $1 AND status = 'open'",
        )
        .bind(reported)
        .bind(mod_id)
        .bind(&note)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            "UPDATE reports SET status = $2, resolved_at = now(), resolved_by = $3,
                                resolution_note = $4
             WHERE id = $1",
        )
        .bind(id)
        .bind(closed_status(req.action))
        .bind(mod_id)
        .bind(&note)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    if req.action == ModAction::Ban {
        state.hub.sign_out(reported);
        tracing::info!(moderator = %mod_id, banned = %reported, "player banned");
    }
    Ok(())
}

/// Lift a ban. The player can sign in again; their old reports stay closed.
pub async fn unban(
    State(state): State<AppState>,
    Moderator(mod_id): Moderator,
    Path(user_id): Path<Uuid>,
) -> Result<(), ApiError> {
    let lifted = sqlx::query(
        "UPDATE users SET banned_at = NULL, banned_by = NULL, ban_reason = ''
         WHERE id = $1 AND banned_at IS NOT NULL",
    )
    .bind(user_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if lifted == 0 {
        return Err(ApiError::NotFound("That player is not banned."));
    }
    tracing::info!(moderator = %mod_id, unbanned = %user_id, "ban lifted");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dismiss_and_resolve_close_differently() {
        assert_eq!(closed_status(ModAction::Dismiss), "dismissed");
        assert_eq!(closed_status(ModAction::Resolve), "actioned");
        assert_eq!(closed_status(ModAction::Ban), "actioned");
        for action in [ModAction::Dismiss, ModAction::Resolve, ModAction::Ban] {
            assert!(REPORT_STATUSES.contains(&closed_status(action)));
        }
    }

    #[test]
    fn a_ban_needs_a_reason() {
        assert!(clean_note(ModAction::Ban, "   ").is_err());
        assert_eq!(
            clean_note(ModAction::Ban, " spam bot ").unwrap(),
            "spam bot"
        );
        assert_eq!(clean_note(ModAction::Dismiss, "").unwrap(), "");
    }

    #[test]
    fn notes_are_capped() {
        let long = "a".repeat(MAX_MOD_NOTE + 1);
        assert!(clean_note(ModAction::Resolve, &long).is_err());
        assert!(clean_note(ModAction::Resolve, &long[1..]).is_ok());
    }
}
