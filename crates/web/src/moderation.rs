//! The moderation dashboard: a queue of reports and the tools to close them.
//! Only shown to moderators; the API refuses everyone else anyway.

use leptos::prelude::*;
use leptos::task::spawn_local;
use tomo_shared::{
    report_reason_label, ChatMessage, Me, ModAction, ModReport, ModReportDetail, ModUser,
    ResolveReportRequest, Uuid, MAX_MOD_NOTE, REPORT_STATUSES,
};

use crate::api::{self, ApiErr, SessionSignal};
use crate::components::{Avatar, SignInPrompt};

/// "2026-12-29 14:05" in the moderator's own timezone.
fn fmt_date(ms: i64) -> String {
    let d = js_sys::Date::new(&leptos::wasm_bindgen::JsValue::from_f64(ms as f64));
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        d.get_full_year(),
        d.get_month() + 1,
        d.get_date(),
        d.get_hours(),
        d.get_minutes()
    )
}

fn status_label(status: &str) -> &'static str {
    match status {
        "open" => "Open",
        "dismissed" => "Dismissed",
        "actioned" => "Actioned",
        _ => "Unknown",
    }
}

fn name_of(u: &ModUser) -> String {
    match &u.display_name {
        Some(d) => format!("{d} (@{})", u.username),
        None => format!("@{}", u.username),
    }
}

#[component]
pub fn ModDashboard() -> impl IntoView {
    let session = expect_context::<SessionSignal>();
    view! {
        <section class="page">
            <div class="page-head"><h2>"Moderation"</h2></div>
            {move || match session.get() {
                None => view! { <SignInPrompt what="review reports" /> }.into_any(),
                Some(_) => view! { <ModGate /> }.into_any(),
            }}
        </section>
    }
}

/// Checks the moderator flag first, so other people see a plain message instead of errors.
#[component]
fn ModGate() -> impl IntoView {
    let session = expect_context::<SessionSignal>();
    let me = LocalResource::new(move || {
        let token = session.get().map(|s| s.token);
        async move {
            match token {
                Some(t) => api::get::<Me>("/me", Some(&t)).await,
                None => Err(ApiErr::Unauthorized),
            }
        }
    });
    move || match me.get() {
        None => view! { <p class="muted">"Checking…"</p> }.into_any(),
        Some(Err(e)) => view! { <p class="error">{api::handle_err(session, e)}</p> }.into_any(),
        Some(Ok(me)) if !me.is_moderator => {
            view! { <p class="muted">"This page is only for moderators."</p> }.into_any()
        }
        Some(Ok(_)) => view! { <ReportQueue /> }.into_any(),
    }
}

#[component]
fn ReportQueue() -> impl IntoView {
    let session = expect_context::<SessionSignal>();
    let status = RwSignal::new("open".to_string());
    let selected = RwSignal::new(None::<Uuid>);
    let version = RwSignal::new(0u32);

    let reports = LocalResource::new(move || {
        version.get();
        let st = status.get();
        let token = session.get().map(|s| s.token);
        async move {
            match token {
                Some(t) => {
                    api::get::<Vec<ModReport>>(&format!("/mod/reports?status={st}"), Some(&t)).await
                }
                None => Err(ApiErr::Unauthorized),
            }
        }
    });

    // Back to the list after closing a report, with fresh data.
    let on_done = Callback::new(move |_: ()| {
        selected.set(None);
        version.update(|v| *v += 1);
    });

    view! {
        {move || match selected.get() {
            Some(id) => view! {
                <button class="btn small ghost" on:click=move |_| selected.set(None)>"← Back to reports"</button>
                <ReportDetail id=id on_done=on_done />
            }
                .into_any(),
            None => view! {
                <div class="row mod-tabs">
                    {REPORT_STATUSES
                        .iter()
                        .map(|st| {
                            let st = st.to_string();
                            let key = st.clone();
                            view! {
                                <button
                                    class="chip pick"
                                    class:on=move || status.get() == key
                                    on:click=move |_| status.set(st.clone())
                                >
                                    {status_label(&st)}
                                </button>
                            }
                        })
                        .collect_view()}
                    <button class="btn small ghost" on:click=move |_| version.update(|v| *v += 1)>"Refresh"</button>
                </div>
                {move || match reports.get() {
                    None => view! { <p class="muted">"Loading reports…"</p> }.into_any(),
                    Some(Err(e)) => view! { <p class="error">{api::handle_err(session, e)}</p> }.into_any(),
                    Some(Ok(list)) if list.is_empty() => {
                        view! { <p class="muted">"Nothing here. The queue is clear."</p> }.into_any()
                    }
                    Some(Ok(list)) => view! {
                        <div class="list mod-list">
                            {list.into_iter().map(|r| view! { <ReportRow report=r selected=selected /> }).collect_view()}
                        </div>
                    }
                        .into_any(),
                }}
            }
                .into_any(),
        }}
    }
}

#[component]
fn ReportRow(report: ModReport, selected: RwSignal<Option<Uuid>>) -> impl IntoView {
    let id = report.id;
    let reported = report.reported.clone();
    view! {
        <button class="row-item mod-row" on:click=move |_| selected.set(Some(id))>
            <Avatar
                emoji=reported.avatar.clone().unwrap_or_else(|| "?".into())
                hue=reported.hue
                image=reported.avatar_url.clone()
            />
            <div class="grow">
                <b>{name_of(&reported)}</b>
                {reported.banned.then(|| view! { <span class="chip danger-chip">"Banned"</span> })}
                <div class="muted">
                    {report_reason_label(&report.reason).to_string()} " · reported by " {name_of(&report.reporter)}
                </div>
            </div>
            <div class="side">
                <span>{fmt_date(report.created_at_ms)}</span>
                {(report.open_against > 1)
                    .then(|| view! { <span class="badge">{format!("{} open", report.open_against)}</span> })}
            </div>
        </button>
    }
}

#[component]
fn PersonCard(label: &'static str, user: ModUser) -> impl IntoView {
    view! {
        <div class="mod-person">
            <span class="eyebrow">{label}</span>
            <div class="row">
                <Avatar emoji=user.avatar.clone().unwrap_or_else(|| "?".into()) hue=user.hue image=user.avatar_url.clone() />
                <div>
                    <b>{name_of(&user)}</b>
                    {user.banned.then(|| view! { <span class="chip danger-chip">"Banned"</span> })}
                    {(user.display_name.is_none()).then(|| view! { <div class="muted">"No profile yet"</div> })}
                </div>
            </div>
            {(user.banned && !user.ban_reason.is_empty())
                .then(|| view! { <p class="muted">"Ban reason: " {user.ban_reason.clone()}</p> })}
        </div>
    }
}

#[component]
fn ReportDetail(id: Uuid, on_done: Callback<()>) -> impl IntoView {
    let session = expect_context::<SessionSignal>();
    let version = RwSignal::new(0u32);
    let detail = LocalResource::new(move || {
        version.get();
        let token = session.get().map(|s| s.token);
        async move {
            match token {
                Some(t) => {
                    api::get::<ModReportDetail>(&format!("/mod/reports/{id}"), Some(&t)).await
                }
                None => Err(ApiErr::Unauthorized),
            }
        }
    });

    move || match detail.get() {
        None => view! { <p class="muted">"Loading report…"</p> }.into_any(),
        Some(Err(e)) => view! { <p class="error">{api::handle_err(session, e)}</p> }.into_any(),
        Some(Ok(d)) => {
            let r = d.report.clone();
            let reporter_id = r.reporter.user_id;
            let reporter_name = name_of(&r.reporter);
            let reported_name = name_of(&r.reported);
            let is_open = r.status == "open";
            let reported = r.reported.clone();
            view! {
                <div class="panel mod-detail">
                    <div class="row">
                        <h3>{report_reason_label(&r.reason).to_string()}</h3>
                        <span class="chip">{status_label(&r.status)}</span>
                        <span class="muted">{fmt_date(r.created_at_ms)}</span>
                    </div>
                    <div class="mod-people">
                        <PersonCard label="Reported" user=r.reported.clone() />
                        <PersonCard label="Reporter" user=r.reporter.clone() />
                    </div>
                    <p class="sub">"What the reporter said"</p>
                    <p class="mod-text">
                        {if r.details.is_empty() { "(no details given)".to_string() } else { r.details.clone() }}
                    </p>
                    {(!r.resolution_note.is_empty() || r.resolved_at_ms.is_some()).then(|| view! {
                        <p class="sub">"Outcome"</p>
                        <p class="mod-text">
                            {r.resolved_at_ms.map(fmt_date).unwrap_or_default()} " · "
                            {if r.resolution_note.is_empty() { "(no note)".to_string() } else { r.resolution_note.clone() }}
                        </p>
                    })}

                    <p class="sub">{format!("Their chat ({} messages)", d.conversation.len())}</p>
                    <Conversation
                        messages=d.conversation.clone()
                        reporter_id=reporter_id
                        reporter_name=reporter_name
                        reported_name=reported_name
                    />

                    {(!d.other_reports.is_empty()).then(|| view! {
                        <p class="sub">{format!("Other reports against this player ({})", d.other_reports.len())}</p>
                        <ul class="mod-others">
                            {d.other_reports.iter().map(|o| view! {
                                <li>
                                    <b>{report_reason_label(&o.reason).to_string()}</b>
                                    " · " {status_label(&o.status)} " · " {fmt_date(o.created_at_ms)}
                                    " · by " {name_of(&o.reporter)}
                                    {(!o.details.is_empty()).then(|| view! { <div class="muted">{o.details.clone()}</div> })}
                                </li>
                            }).collect_view()}
                        </ul>
                    })}

                    {if is_open {
                        view! { <ResolveForm id=id on_done=on_done /> }.into_any()
                    } else if reported.banned {
                        view! { <UnbanButton user=reported.clone() on_done=Callback::new(move |_| version.update(|v| *v += 1)) /> }.into_any()
                    } else {
                        ().into_any()
                    }}
                </div>
            }
                .into_any()
        }
    }
}

#[component]
fn Conversation(
    messages: Vec<ChatMessage>,
    reporter_id: Uuid,
    reporter_name: String,
    reported_name: String,
) -> impl IntoView {
    if messages.is_empty() {
        return view! { <p class="muted">"They never chatted on Tomo."</p> }.into_any();
    }
    view! {
        <div class="mod-chat">
            {messages
                .into_iter()
                .map(|m| {
                    // The reporter's messages sit on the right, like in their own chat window.
                    let by_reporter = m.sender_id == reporter_id;
                    let who = if by_reporter { reporter_name.clone() } else { reported_name.clone() };
                    view! {
                        <div class="msg" class:mine=by_reporter>
                            <div class="bubble" class:mine=by_reporter>{m.body}</div>
                            <span class="meta">{who} " · " {fmt_date(m.created_at_ms)}</span>
                        </div>
                    }
                })
                .collect_view()}
        </div>
    }
    .into_any()
}

#[component]
fn ResolveForm(id: Uuid, on_done: Callback<()>) -> impl IntoView {
    let session = expect_context::<SessionSignal>();
    let note = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let confirm_ban = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);

    let act = move |action: ModAction| {
        let Some(s) = session.get_untracked() else {
            return;
        };
        busy.set(true);
        error.set(None);
        let req = ResolveReportRequest {
            action,
            note: note.get_untracked(),
        };
        spawn_local(async move {
            match api::post_unit(&format!("/mod/reports/{id}/resolve"), Some(&s.token), &req).await
            {
                Ok(()) => on_done.run(()),
                Err(e) => error.set(Some(api::handle_err(session, e))),
            }
            busy.set(false);
        });
    };

    view! {
        <div class="mod-actions">
            <label class="field">
                <span>{move || format!("Note ({}/{MAX_MOD_NOTE}), required for a ban", note.get().chars().count())}</span>
                <textarea
                    rows="2"
                    maxlength=MAX_MOD_NOTE.to_string()
                    placeholder="What you decided and why"
                    prop:value=move || note.get()
                    on:input:target=move |ev| note.set(ev.target().value())
                ></textarea>
            </label>
            {move || error.get().map(|e| view! { <p class="error">{e}</p> })}
            <div class="row end">
                <button class="btn ghost" disabled=move || busy.get() on:click=move |_| act(ModAction::Dismiss)>
                    "Dismiss"
                </button>
                <button class="btn ghost" disabled=move || busy.get() on:click=move |_| act(ModAction::Resolve)>
                    "Mark dealt with"
                </button>
                {move || if confirm_ban.get() {
                    view! {
                        <button class="btn ghost" on:click=move |_| confirm_ban.set(false)>"Cancel"</button>
                        <button class="btn danger" disabled=move || busy.get() on:click=move |_| act(ModAction::Ban)>
                            "Yes, ban this player"
                        </button>
                    }
                        .into_any()
                } else {
                    view! {
                        <button class="btn danger" disabled=move || busy.get() on:click=move |_| confirm_ban.set(true)>
                            "Ban…"
                        </button>
                    }
                        .into_any()
                }}
            </div>
            {move || confirm_ban.get().then(|| view! {
                <p class="muted">
                    "Banning signs them out everywhere, blocks future sign-ins, hides them from everyone, "
                    "and closes every open report against them."
                </p>
            })}
        </div>
    }
}

#[component]
fn UnbanButton(user: ModUser, on_done: Callback<()>) -> impl IntoView {
    let session = expect_context::<SessionSignal>();
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let uid = user.user_id;
    let unban = move |_| {
        let Some(s) = session.get_untracked() else {
            return;
        };
        busy.set(true);
        spawn_local(async move {
            match api::post_unit(&format!("/mod/users/{uid}/unban"), Some(&s.token), &()).await {
                Ok(()) => on_done.run(()),
                Err(e) => error.set(Some(api::handle_err(session, e))),
            }
            busy.set(false);
        });
    };
    view! {
        <div class="mod-actions">
            {move || error.get().map(|e| view! { <p class="error">{e}</p> })}
            <div class="row end">
                <button class="btn ghost" disabled=move || busy.get() on:click=unban>"Lift the ban"</button>
            </div>
        </div>
    }
}
