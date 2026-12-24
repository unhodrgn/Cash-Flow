//! Linked-split invites, counterparty links, and proposal synchronization (decision 0012).

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{
    Money,
    input::EventInput,
    notifications::NotificationPayload,
    splits::{
        ProposalCandidate, ProposalStatus, ProposedKind, extract_proposals, is_material_change,
    },
};

const LIST_LIMIT: i64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkInviteCreated {
    pub code: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkInvitePreview {
    pub sender_display_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SplitProposalView {
    pub id: Uuid,
    pub direction: SplitDirection,
    pub status: ProposalStatus,
    pub version: i32,
    pub proposed_kind: ProposedKind,
    pub occurred_on: Date,
    pub description: String,
    pub amount: Money,
    /// Linked peer's display name (never email).
    pub peer_display_name: String,
    /// The viewing user's own counterparty ID corresponding to the peer.
    pub counterparty_id: Uuid,
    /// The viewing user's own entry ID (sender's entry for outgoing, recipient's entry for incoming).
    pub entry_id: Option<Uuid>,
    /// True when viewing an incoming proposal whose accepted entry has already been voided.
    pub recipient_entry_void: bool,
    /// True when accepting/updating requires choosing an open asset account matching `amount.currency`.
    pub needs_account_pick: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SplitList {
    pub incoming: Vec<SplitProposalView>,
    pub outgoing: Vec<SplitProposalView>,
    pub pending_count: i64,
}

#[derive(Debug, Clone)]
pub struct LockedProposal {
    pub id: Uuid,
    pub sender_user_id: Uuid,
    pub recipient_user_id: Uuid,
    pub recipient_counterparty_id: Uuid,
    pub recipient_entry_id: Option<Uuid>,
    pub proposed_kind: ProposedKind,
    pub occurred_on: Date,
    pub description: String,
    pub amount_minor: i64,
    pub currency: String,
    pub status: ProposalStatus,
    pub version: i32,
}

struct PeerLink {
    peer_user_id: Uuid,
    peer_counterparty_id: Uuid,
}

struct ExistingProposal {
    id: Uuid,
    sender_counterparty_id: Uuid,
    recipient_user_id: Uuid,
    recipient_counterparty_id: Uuid,
    proposed_kind: ProposedKind,
    occurred_on: Date,
    description: String,
    amount_minor: i64,
    currency: String,
    status: ProposalStatus,
    version: i32,
}

pub async fn has_active_link_for_counterparty(
    tx: &mut PgConnection,
    user_id: Uuid,
    counterparty_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM counterparty_links
               WHERE (user_a_id = $1 AND counterparty_a_id = $2)
                  OR (user_b_id = $1 AND counterparty_b_id = $2)
           ) AS "exists!""#,
        user_id,
        counterparty_id,
    )
    .fetch_one(tx)
    .await
}

/// Revokes any prior unaccepted invite for this counterparty and inserts a fresh one.
pub async fn create_link_invite(
    tx: &mut PgConnection,
    sender_user_id: Uuid,
    sender_counterparty_id: Uuid,
    code_hash: &[u8; 32],
    expires_at: OffsetDateTime,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE counterparty_link_invites
         SET revoked_at = now()
         WHERE sender_user_id = $1
           AND sender_counterparty_id = $2
           AND accepted_at IS NULL
           AND revoked_at IS NULL",
        sender_user_id,
        sender_counterparty_id,
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "INSERT INTO counterparty_link_invites (code_hash, sender_user_id, sender_counterparty_id, expires_at)
         VALUES ($1, $2, $3, $4)",
        code_hash.as_slice(),
        sender_user_id,
        sender_counterparty_id,
        expires_at,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn preview_link_invite(
    tx: &mut PgConnection,
    code_hash: &[u8; 32],
) -> sqlx::Result<Option<LinkInvitePreview>> {
    let row = sqlx::query!(
        r#"SELECT sender_display_name AS "sender_display_name!",
                  expires_at AS "expires_at!"
           FROM preview_counterparty_link_invite($1)"#,
        code_hash.as_slice(),
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| LinkInvitePreview {
        sender_display_name: r.sender_display_name,
        expires_at: r.expires_at,
    }))
}

pub async fn accept_link_invite(
    tx: &mut PgConnection,
    code_hash: &[u8; 32],
    recipient_counterparty_id: Uuid,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        r#"SELECT accept_counterparty_link_invite($1, $2) AS "id!""#,
        code_hash.as_slice(),
        recipient_counterparty_id,
    )
    .fetch_one(tx)
    .await
}

pub async fn prune_inactive_invites(tx: &mut PgConnection) -> sqlx::Result<u64> {
    let res = sqlx::query!(
        "DELETE FROM counterparty_link_invites
         WHERE expires_at <= now() OR revoked_at IS NOT NULL OR accepted_at IS NOT NULL"
    )
    .execute(tx)
    .await?;
    Ok(res.rows_affected())
}

/// Revokes any open invites and deletes the counterparty link (historical entries remain intact).
pub async fn delete_link_for_counterparty(
    tx: &mut PgConnection,
    user_id: Uuid,
    counterparty_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query!(
        "UPDATE counterparty_link_invites
         SET revoked_at = now()
         WHERE sender_user_id = $1
           AND sender_counterparty_id = $2
           AND accepted_at IS NULL
           AND revoked_at IS NULL",
        user_id,
        counterparty_id,
    )
    .execute(&mut *tx)
    .await?;

    let deleted = sqlx::query!(
        "DELETE FROM counterparty_links
         WHERE (user_a_id = $1 AND counterparty_a_id = $2)
            OR (user_b_id = $1 AND counterparty_b_id = $2)",
        user_id,
        counterparty_id,
    )
    .execute(tx)
    .await?
    .rows_affected();
    Ok(deleted > 0)
}

/// True when `entry_id` was created by accepting an incoming split proposal (prevents ping-pong loops).
pub async fn is_accepted_recipient_entry(
    tx: &mut PgConnection,
    user_id: Uuid,
    entry_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM split_proposals
               WHERE recipient_user_id = $1 AND recipient_entry_id = $2
           ) AS "exists!""#,
        user_id,
        entry_id,
    )
    .fetch_one(tx)
    .await
}

async fn notify_peer(
    tx: &mut PgConnection,
    proposal_id: Uuid,
    payload: &NotificationPayload,
) -> sqlx::Result<()> {
    let json = serde_json::to_value(payload).expect("split notification payload serializes");
    sqlx::query!(
        "SELECT notify_split_recipient($1, $2, $3, $4)",
        proposal_id,
        payload.kind_str(),
        payload.dedupe_key(),
        json,
    )
    .execute(tx)
    .await?;
    Ok(())
}

async fn load_linked_peers(
    tx: &mut PgConnection,
    sender_user_id: Uuid,
) -> sqlx::Result<HashMap<Uuid, PeerLink>> {
    let rows = sqlx::query!(
        r#"SELECT user_a_id, counterparty_a_id, user_b_id, counterparty_b_id
           FROM counterparty_links
           WHERE user_a_id = $1 OR user_b_id = $1"#,
        sender_user_id,
    )
    .fetch_all(tx)
    .await?;
    let mut map = HashMap::with_capacity(rows.len());
    for r in rows {
        if r.user_a_id == sender_user_id {
            map.insert(
                r.counterparty_a_id,
                PeerLink {
                    peer_user_id: r.user_b_id,
                    peer_counterparty_id: r.counterparty_b_id,
                },
            );
        } else {
            map.insert(
                r.counterparty_b_id,
                PeerLink {
                    peer_user_id: r.user_a_id,
                    peer_counterparty_id: r.counterparty_a_id,
                },
            );
        }
    }
    Ok(map)
}

/// Locked, so the recipient cannot accept or apply a void between this read and the update; the
/// recipients' accounts first, in the order an account deletion takes the two.
async fn load_sender_proposals(
    tx: &mut PgConnection,
    sender_user_id: Uuid,
    sender_entry_id: Uuid,
) -> sqlx::Result<Vec<ExistingProposal>> {
    sqlx::query!("SELECT lock_split_recipients($1)", sender_entry_id)
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query!(
        "SELECT id, sender_counterparty_id, recipient_user_id, recipient_counterparty_id,
                proposed_kind, occurred_on, description, amount_minor, currency::text AS \"currency!\",
                status, version
         FROM split_proposals
         WHERE sender_user_id = $1 AND sender_entry_id = $2
         FOR UPDATE",
        sender_user_id,
        sender_entry_id,
    )
    .fetch_all(tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ExistingProposal {
            id: r.id,
            sender_counterparty_id: r.sender_counterparty_id,
            recipient_user_id: r.recipient_user_id,
            recipient_counterparty_id: r.recipient_counterparty_id,
            proposed_kind: ProposedKind::parse(&r.proposed_kind).expect("db kind check"),
            occurred_on: r.occurred_on,
            description: r.description,
            amount_minor: r.amount_minor,
            currency: r.currency,
            status: ProposalStatus::parse(&r.status).expect("db status check"),
            version: r.version,
        })
        .collect())
}

async fn sender_display_name(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<String> {
    sqlx::query_scalar!("SELECT display_name FROM users WHERE id = $1", user_id,)
        .fetch_one(tx)
        .await
}

async fn mark_proposal_voided_or_cancelled(
    tx: &mut PgConnection,
    p: &ExistingProposal,
    sender_name: &str,
) -> sqlx::Result<()> {
    match p.status {
        ProposalStatus::Pending | ProposalStatus::Declined => {
            sqlx::query!(
                "UPDATE split_proposals
                 SET status = 'cancelled', updated_at = now()
                 WHERE id = $1",
                p.id,
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!("SELECT clear_split_notifications($1)", p.id)
                .execute(tx)
                .await?;
        }
        ProposalStatus::Accepted | ProposalStatus::SenderUpdated => {
            sqlx::query!(
                "UPDATE split_proposals
                 SET status = 'sender_voided', updated_at = now()
                 WHERE id = $1",
                p.id,
            )
            .execute(&mut *tx)
            .await?;
            notify_peer(
                tx,
                p.id,
                &NotificationPayload::SplitVoided {
                    proposal_id: p.id,
                    sender_name: sender_name.into(),
                    description: p.description.clone(),
                    amount: Money {
                        amount_minor: p.amount_minor,
                        currency: p.currency.clone(),
                    },
                },
            )
            .await?;
        }
        ProposalStatus::Cancelled | ProposalStatus::SenderVoided => {}
    }
    Ok(())
}

/// Whether the proposal's recipient is in an entry with these candidates. They may be in it as another
/// counterparty than the proposal's, if they were linked again.
fn contains_recipient(
    candidates: &[ProposalCandidate],
    p: &ExistingProposal,
    peers: &HashMap<Uuid, PeerLink>,
) -> bool {
    candidates.iter().any(|c| {
        c.counterparty_id == p.sender_counterparty_id
            || peers
                .get(&c.counterparty_id)
                .is_some_and(|l| l.peer_user_id == p.recipient_user_id)
    })
}

/// Synchronizes outbound split proposals after creating or editing a sender's entry; `previous` is
/// the event before an edit.
pub async fn sync_after_save(
    tx: &mut PgConnection,
    sender_user_id: Uuid,
    sender_entry_id: Uuid,
    occurred_on: Date,
    description: &str,
    previous: Option<&EventInput>,
    event: &EventInput,
) -> sqlx::Result<()> {
    if is_accepted_recipient_entry(tx, sender_user_id, sender_entry_id).await? {
        return Ok(());
    }

    let candidates = extract_proposals(event);
    let existing = load_sender_proposals(tx, sender_user_id, sender_entry_id).await?;
    if candidates.is_empty() && existing.is_empty() {
        return Ok(());
    }

    let peers = load_linked_peers(tx, sender_user_id).await?;
    if peers.is_empty() && existing.is_empty() {
        return Ok(());
    }

    let sender_name = sender_display_name(tx, sender_user_id).await?;
    let mut active_recipients = HashSet::new();

    for cand in &candidates {
        let Some(link) = peers.get(&cand.counterparty_id) else {
            continue;
        };
        active_recipients.insert(link.peer_user_id);

        let money = Money {
            amount_minor: cand.amount_minor,
            currency: cand.currency.clone(),
        };

        let (proposal_id, version, status) = if let Some(prev) = existing
            .iter()
            .find(|p| p.recipient_user_id == link.peer_user_id)
        {
            let changed = prev.proposed_kind != cand.kind
                || prev.amount_minor != cand.amount_minor
                || prev.currency != cand.currency
                || prev.occurred_on != occurred_on
                || prev.description != description;
            let material = is_material_change(
                prev.proposed_kind,
                prev.amount_minor,
                &prev.currency,
                prev.occurred_on,
                cand.kind,
                cand.amount_minor,
                &cand.currency,
                occurred_on,
            );

            let relinked = prev.sender_counterparty_id != cand.counterparty_id
                || prev.recipient_counterparty_id != link.peer_counterparty_id;

            let status = match prev.status {
                ProposalStatus::Pending if changed || relinked => ProposalStatus::Pending,
                ProposalStatus::Declined if material => ProposalStatus::Pending,
                ProposalStatus::Cancelled => ProposalStatus::Pending,
                ProposalStatus::Accepted | ProposalStatus::SenderUpdated if changed => {
                    ProposalStatus::SenderUpdated
                }
                ProposalStatus::SenderVoided => ProposalStatus::SenderUpdated,
                _ => {
                    // Nothing new for the recipient, but later edits look for this person.
                    if prev.sender_counterparty_id != cand.counterparty_id {
                        sqlx::query!(
                            "UPDATE split_proposals SET sender_counterparty_id = $2 WHERE id = $1",
                            prev.id,
                            cand.counterparty_id,
                        )
                        .execute(&mut *tx)
                        .await?;
                    }
                    continue;
                }
            };
            let version = prev.version + 1;
            // An entry the recipient of a cancelled proposal had is void by now; accepting again
            // creates a new one, on the person who is linked now.
            sqlx::query!(
                "UPDATE split_proposals
                 SET proposed_kind = $2, occurred_on = $3, description = $4,
                     amount_minor = $5, currency = $6, status = $7, version = $8,
                     recipient_entry_id =
                         CASE WHEN $7 = 'pending' THEN NULL ELSE recipient_entry_id END,
                     sender_counterparty_id = $9,
                     recipient_counterparty_id =
                         CASE WHEN $7 = 'pending' THEN $10 ELSE recipient_counterparty_id END,
                     updated_at = now()
                 WHERE id = $1",
                prev.id,
                cand.kind.as_str(),
                occurred_on,
                description,
                cand.amount_minor,
                cand.currency,
                status.as_str(),
                version,
                cand.counterparty_id,
                link.peer_counterparty_id,
            )
            .execute(&mut *tx)
            .await?;
            (prev.id, version, status)
        } else {
            let proposal_id = sqlx::query_scalar!(
                "INSERT INTO split_proposals
                     (sender_user_id, sender_entry_id, sender_counterparty_id,
                      recipient_user_id, recipient_counterparty_id, proposed_kind,
                      occurred_on, description, amount_minor, currency)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                 RETURNING id",
                sender_user_id,
                sender_entry_id,
                cand.counterparty_id,
                link.peer_user_id,
                link.peer_counterparty_id,
                cand.kind.as_str(),
                occurred_on,
                description,
                cand.amount_minor,
                cand.currency,
            )
            .fetch_one(&mut *tx)
            .await?;
            (proposal_id, 1, ProposalStatus::Pending)
        };

        let sender_name = sender_name.clone();
        let payload = if status == ProposalStatus::SenderUpdated {
            NotificationPayload::SplitUpdated {
                proposal_id,
                version,
                sender_name,
                proposed_kind: cand.kind,
                description: description.into(),
                amount: money,
                occurred_on,
            }
        } else {
            NotificationPayload::SplitReceived {
                proposal_id,
                version,
                sender_name,
                proposed_kind: cand.kind,
                description: description.into(),
                amount: money,
                occurred_on,
            }
        };
        notify_peer(tx, proposal_id, &payload).await?;
    }

    let previous = previous.map(extract_proposals).unwrap_or_default();
    // Any previously proposed recipient no longer present in the edited entry. One who is only
    // unlinked is still in it: just an outdated offer or update that waits for them is withdrawn.
    for prev in &existing {
        if active_recipients.contains(&prev.recipient_user_id) {
            continue;
        }
        let close = match candidates
            .iter()
            .find(|c| c.counterparty_id == prev.sender_counterparty_id)
        {
            // `accepted` can also mean that they left in an earlier edit and kept their entry.
            None => {
                prev.status != ProposalStatus::Accepted
                    || contains_recipient(&previous, prev, &peers)
            }
            Some(cand) => {
                // Linked, but not to this recipient: the share was just offered to someone else.
                let outdated = peers.contains_key(&cand.counterparty_id)
                    || is_material_change(
                        prev.proposed_kind,
                        prev.amount_minor,
                        &prev.currency,
                        prev.occurred_on,
                        cand.kind,
                        cand.amount_minor,
                        &cand.currency,
                        occurred_on,
                    );
                if outdated && prev.status == ProposalStatus::SenderUpdated {
                    // Withdraws the update only: the recipient keeps the entry they accepted.
                    mark_status(tx, prev.id, ProposalStatus::Accepted).await?;
                    sqlx::query!("SELECT clear_split_notifications($1)", prev.id)
                        .execute(&mut *tx)
                        .await?;
                }
                outdated && prev.status == ProposalStatus::Pending
            }
        };
        if close {
            mark_proposal_voided_or_cancelled(tx, prev, &sender_name).await?;
        }
    }

    Ok(())
}

/// Synchronizes outbound split proposals after voiding a sender's entry; `event` is what it was.
pub async fn sync_after_void(
    tx: &mut PgConnection,
    sender_user_id: Uuid,
    sender_entry_id: Uuid,
    event: &EventInput,
) -> sqlx::Result<()> {
    if is_accepted_recipient_entry(tx, sender_user_id, sender_entry_id).await? {
        return Ok(());
    }
    let existing = load_sender_proposals(tx, sender_user_id, sender_entry_id).await?;
    if existing.is_empty() {
        return Ok(());
    }
    let candidates = extract_proposals(event);
    let peers = load_linked_peers(tx, sender_user_id).await?;
    let sender_name = sender_display_name(tx, sender_user_id).await?;
    for prev in &existing {
        // One who left in an earlier edit and kept their entry has nothing to do with this void.
        if prev.status != ProposalStatus::Accepted || contains_recipient(&candidates, prev, &peers)
        {
            mark_proposal_voided_or_cancelled(tx, prev, &sender_name).await?;
        }
    }
    Ok(())
}

async fn build_view_query(
    tx: &mut PgConnection,
    user_id: Uuid,
    proposal_id: Option<Uuid>,
) -> sqlx::Result<(Vec<SplitProposalView>, Vec<SplitProposalView>)> {
    let incoming_rows = sqlx::query!(
        r#"SELECT p.id, p.status, p.version, p.proposed_kind, p.occurred_on,
                  p.description, p.amount_minor, p.currency::text AS "currency!",
                  u.display_name AS "peer_display_name!",
                  p.recipient_counterparty_id AS counterparty_id,
                  p.recipient_entry_id,
                  COALESCE(e.status = 'void', false) AS "recipient_entry_void!",
                  EXISTS (
                      SELECT 1
                      FROM postings ps
                      JOIN accounts a ON a.id = ps.account_id
                      WHERE ps.entry_id = p.recipient_entry_id
                        AND a.kind IN ('bank', 'cash', 'wallet', 'deposit', 'other_asset')
                        AND NOT a.archived
                        AND a.currency = p.currency
                  ) AS "has_compatible_account!",
                  p.updated_at
           FROM split_proposals p
           JOIN users u ON u.id = p.sender_user_id
           LEFT JOIN entries e ON e.id = p.recipient_entry_id
           WHERE p.recipient_user_id = $1
             AND ($2::uuid IS NULL OR p.id = $2)
           ORDER BY
             CASE WHEN p.status IN ('pending', 'sender_updated', 'sender_voided') THEN 0 ELSE 1 END,
             p.updated_at DESC,
             p.id DESC
           LIMIT $3"#,
        user_id,
        proposal_id,
        LIST_LIMIT,
    )
    .fetch_all(&mut *tx)
    .await?;

    let incoming = incoming_rows
        .into_iter()
        .map(|r| {
            let proposed_kind = ProposedKind::parse(&r.proposed_kind).expect("db kind check");
            let status = ProposalStatus::parse(&r.status).expect("db status check");
            let needs_account_pick = proposed_kind.needs_account()
                && matches!(
                    status,
                    ProposalStatus::Pending | ProposalStatus::SenderUpdated
                )
                && !r.has_compatible_account;
            SplitProposalView {
                id: r.id,
                direction: SplitDirection::Incoming,
                status,
                version: r.version,
                proposed_kind,
                occurred_on: r.occurred_on,
                description: r.description,
                amount: Money {
                    amount_minor: r.amount_minor,
                    currency: r.currency,
                },
                peer_display_name: r.peer_display_name,
                counterparty_id: r.counterparty_id,
                entry_id: r.recipient_entry_id,
                recipient_entry_void: r.recipient_entry_void,
                needs_account_pick,
                updated_at: r.updated_at,
            }
        })
        .collect();

    let outgoing_rows = sqlx::query!(
        r#"SELECT p.id, p.status, p.version, p.proposed_kind, p.occurred_on,
                  p.description, p.amount_minor, p.currency::text AS "currency!",
                  u.display_name AS "peer_display_name!",
                  p.sender_counterparty_id AS counterparty_id,
                  p.sender_entry_id,
                  p.updated_at
           FROM split_proposals p
           JOIN users u ON u.id = p.recipient_user_id
           WHERE p.sender_user_id = $1
             AND ($2::uuid IS NULL OR p.id = $2)
           ORDER BY p.updated_at DESC, p.id DESC
           LIMIT $3"#,
        user_id,
        proposal_id,
        LIST_LIMIT,
    )
    .fetch_all(tx)
    .await?;

    let outgoing = outgoing_rows
        .into_iter()
        .map(|r| SplitProposalView {
            id: r.id,
            direction: SplitDirection::Outgoing,
            status: ProposalStatus::parse(&r.status).expect("db status check"),
            version: r.version,
            proposed_kind: ProposedKind::parse(&r.proposed_kind).expect("db kind check"),
            occurred_on: r.occurred_on,
            description: r.description,
            amount: Money {
                amount_minor: r.amount_minor,
                currency: r.currency,
            },
            peer_display_name: r.peer_display_name,
            counterparty_id: r.counterparty_id,
            entry_id: Some(r.sender_entry_id),
            recipient_entry_void: false,
            needs_account_pick: false,
            updated_at: r.updated_at,
        })
        .collect();

    Ok((incoming, outgoing))
}

pub async fn list_for_user(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<SplitList> {
    let pending_count = sqlx::query_scalar!(
        r#"SELECT count(*)::bigint AS "count!"
           FROM split_proposals
           WHERE recipient_user_id = $1
             AND status IN ('pending', 'sender_updated', 'sender_voided')"#,
        user_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    let (incoming, outgoing) = build_view_query(tx, user_id, None).await?;
    Ok(SplitList {
        incoming,
        outgoing,
        pending_count,
    })
}

pub async fn get_view_for_user(
    tx: &mut PgConnection,
    user_id: Uuid,
    proposal_id: Uuid,
) -> sqlx::Result<Option<SplitProposalView>> {
    let (mut incoming, mut outgoing) = build_view_query(tx, user_id, Some(proposal_id)).await?;
    Ok(incoming.pop().or_else(|| outgoing.pop()))
}

/// Moves a pending proposal to the recipient's person of the current link with the sender, if any:
/// they may have linked again since the sender last saved the entry.
pub async fn move_pending_to_current_link(
    tx: &mut PgConnection,
    recipient_user_id: Uuid,
    proposal_id: Uuid,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE split_proposals p
         SET recipient_counterparty_id = l.counterparty_id
         FROM (SELECT user_a_id AS user_id, counterparty_a_id AS counterparty_id,
                      user_b_id AS peer_user_id
               FROM counterparty_links
               UNION ALL
               SELECT user_b_id, counterparty_b_id, user_a_id FROM counterparty_links) l
         WHERE p.id = $1 AND p.recipient_user_id = $2 AND p.status = 'pending'
           AND l.user_id = p.recipient_user_id AND l.peer_user_id = p.sender_user_id
           AND l.counterparty_id <> p.recipient_counterparty_id",
        proposal_id,
        recipient_user_id,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn lock_for_recipient(
    tx: &mut PgConnection,
    recipient_user_id: Uuid,
    proposal_id: Uuid,
) -> sqlx::Result<Option<LockedProposal>> {
    let row = sqlx::query!(
        r#"SELECT id, sender_user_id, recipient_user_id, recipient_counterparty_id,
                  recipient_entry_id, proposed_kind, occurred_on, description,
                  amount_minor, currency::text AS "currency!", status, version
           FROM split_proposals
           WHERE id = $1 AND recipient_user_id = $2
           FOR UPDATE"#,
        proposal_id,
        recipient_user_id,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| LockedProposal {
        id: r.id,
        sender_user_id: r.sender_user_id,
        recipient_user_id: r.recipient_user_id,
        recipient_counterparty_id: r.recipient_counterparty_id,
        recipient_entry_id: r.recipient_entry_id,
        proposed_kind: ProposedKind::parse(&r.proposed_kind).expect("db kind check"),
        occurred_on: r.occurred_on,
        description: r.description,
        amount_minor: r.amount_minor,
        currency: r.currency,
        status: ProposalStatus::parse(&r.status).expect("db status check"),
        version: r.version,
    }))
}

pub async fn mark_accepted(
    tx: &mut PgConnection,
    proposal_id: Uuid,
    recipient_entry_id: Uuid,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE split_proposals
         SET status = 'accepted', recipient_entry_id = $2, updated_at = now()
         WHERE id = $1",
        proposal_id,
        recipient_entry_id,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn mark_status(
    tx: &mut PgConnection,
    proposal_id: Uuid,
    status: ProposalStatus,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE split_proposals SET status = $2, updated_at = now() WHERE id = $1",
        proposal_id,
        status.as_str(),
    )
    .execute(tx)
    .await?;
    Ok(())
}
