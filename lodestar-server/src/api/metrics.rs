//! `GET /metrics` on the dedicated metrics listener.

use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};

use std::sync::atomic::Ordering;

use crate::builds::build_metrics;
use crate::state::AppState;
use crate::updates::metrics::{MetricsInput, RepoMetric, render, render_repo_families};

pub async fn get_metrics(State(state): State<AppState>) -> Response {
    let running: BTreeMap<_, _> = state
        .versions
        .lock()
        .unwrap()
        .iter()
        .map(|(host, versions)| (host.clone(), versions.clone()))
        .collect();
    let latest = state
        .latest
        .lock()
        .unwrap()
        .iter()
        .filter(|(software, _)| state.config.updates.software.contains_key(*software))
        .map(|(software, latest)| (software.clone(), latest.clone()))
        .collect();
    let last_runs = state.updates.last.lock().unwrap().clone();
    let builds = build_metrics(&state).await;
    let mut body = render(&MetricsInput {
        running,
        latest,
        last_runs,
        builds,
    });
    // New families, only with several repos configured, so the one-repo text is unchanged.
    if state.repos.iter().count() > 1 {
        let repos: Vec<RepoMetric> = state
            .repos
            .iter()
            .map(|repo| RepoMetric {
                name: repo.name.clone(),
                fetch_ok: repo.fetch_ok.load(Ordering::Relaxed),
                hosts_ok: true,
                hosts: repo.hosts().len(),
            })
            .collect();
        body.push_str(&render_repo_families(&repos));
    }
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4"),
        )],
        body,
    )
        .into_response()
}
