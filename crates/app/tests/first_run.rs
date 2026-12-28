//! The status bar while a released app fetches its recorder image.
use cpp_tutor_app::{
    scene::SceneRecorder,
    state::AppState,
    views::{editor_pane::Editor, root},
};
use eframe::egui::{pos2, vec2, Context, RawInput, Rect};
use layout::scene::Node;
use runner::EnvStatus;

fn draw(env: EnvStatus) -> Vec<Node> {
    let ctx = Context::default();
    ctx.set_fonts(cpp_tutor_app::theme::fonts());
    let mut s = AppState::new(&ctx, true);
    s.env = Some(env);
    s.scene = SceneRecorder::on();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(740., 480.))),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| root::show(ctx, &mut s, &mut Editor::default()));
    s.scene.take()
}
fn text(nodes: &[Node]) -> String {
    let node = nodes.iter().find(|n| n.id == "env.text").unwrap();
    node.text.clone().unwrap()
}
fn can_retry(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| n.id == "env.retry")
}

#[test]
fn a_download_shows_progress_and_nothing_to_retry() {
    let nodes = draw(EnvStatus::Downloading { done: 3, total: 9 });
    assert!(text(&nodes).contains("3 of 9"), "{}", text(&nodes));
    assert!(!can_retry(&nodes));
}

#[test]
fn a_failed_download_says_why_and_can_be_retried() {
    let nodes = draw(EnvStatus::DownloadFailed("no such host".into()));
    assert!(text(&nodes).contains("no such host"));
    assert!(can_retry(&nodes));
}

#[test]
fn without_docker_there_is_a_way_to_get_it() {
    let get = |env| draw(env).iter().any(|n| n.id == "env.get");
    assert!(get(EnvStatus::DockerMissing));
    for env in [
        EnvStatus::DaemonDown,
        EnvStatus::NotAllowed,
        EnvStatus::WindowsContainers,
    ] {
        assert!(!get(env.clone()) && can_retry(&draw(env)));
    }
}
