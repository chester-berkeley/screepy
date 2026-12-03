use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

use super::{Backend, Compositor, OutputInfo};
use crate::geom::Rect;

const GET_TREE: u32 = 4;
const GET_OUTPUTS: u32 = 3;
const MAGIC: &[u8] = b"i3-ipc";

pub struct Sway {
    socket: PathBuf,
}

#[derive(Deserialize, Default, Clone, Copy)]
struct SwayRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize, Default)]
pub(crate) struct Node {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    rect: SwayRect,
    #[serde(default)]
    window_rect: Option<SwayRect>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    floating_nodes: Vec<Node>,
    #[serde(default)]
    focus: Vec<i64>,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    visible: Option<bool>,
    #[serde(default)]
    fullscreen_mode: i64,
}

#[derive(Deserialize)]
struct Output {
    name: String,
    #[serde(default)]
    focused: bool,
}

struct View<'a> {
    node: &'a Node,
    rank: i32,
    order: usize,
}

impl Sway {
    pub fn new(socket: PathBuf) -> Self {
        Self { socket }
    }

    fn request(&self, kind: u32) -> Option<Vec<u8>> {
        let mut s = UnixStream::connect(&self.socket).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        let mut msg = MAGIC.to_vec();
        msg.extend_from_slice(&0u32.to_ne_bytes());
        msg.extend_from_slice(&kind.to_ne_bytes());
        s.write_all(&msg).ok()?;
        let mut head = [0u8; 14];
        s.read_exact(&mut head).ok()?;
        if &head[..6] != MAGIC {
            return None;
        }
        let len = u32::from_ne_bytes(head[6..10].try_into().ok()?) as usize;
        let mut body = vec![0u8; len];
        s.read_exact(&mut body).ok()?;
        Some(body)
    }
}

fn walk<'a>(node: &'a Node, layer: i32, views: &mut Vec<View<'a>>) {
    if node.nodes.is_empty()
        && node.floating_nodes.is_empty()
        && node.visible.unwrap_or(false)
        && node.rect.width > 0.0
    {
        let rank = if node.fullscreen_mode != 0 { 2 } else { layer };
        views.push(View {
            node,
            rank,
            order: views.len(),
        });
    }
    for n in &node.nodes {
        walk(n, layer, views);
    }
    for n in node.floating_nodes.iter().rev() {
        walk(n, 1, views);
    }
}

pub(crate) fn tree_windows(tree: &Node, output: &OutputInfo) -> Vec<Rect> {
    let Some(out) = tree
        .nodes
        .iter()
        .find(|o| o.name.as_deref() == Some(output.name.as_str()))
    else {
        return Vec::new();
    };
    let Some(ws) = out.nodes.iter().find(|w| out.focus.first() == Some(&w.id)) else {
        return Vec::new();
    };
    let mut views = Vec::new();
    walk(ws, 0, &mut views);
    views.sort_by(|a, b| {
        b.rank
            .cmp(&a.rank)
            .then(b.node.focused.cmp(&a.node.focused))
            .then(a.order.cmp(&b.order))
    });
    views
        .iter()
        .map(|v| {
            let n = v.node;
            let w = n.window_rect.filter(|w| w.width > 0.0).unwrap_or(SwayRect {
                x: 0.0,
                y: 0.0,
                width: n.rect.width,
                height: n.rect.height,
            });
            Rect::new(
                n.rect.x + w.x - output.x,
                n.rect.y + w.y - output.y,
                w.width,
                w.height,
            )
        })
        .collect()
}

impl Compositor for Sway {
    fn backend(&self) -> Backend {
        Backend::Sway
    }

    fn focused_output(&self) -> Option<String> {
        let outs: Vec<Output> = serde_json::from_slice(&self.request(GET_OUTPUTS)?).ok()?;
        outs.into_iter().find(|o| o.focused).map(|o| o.name)
    }

    fn windows(&self, output: &OutputInfo) -> Vec<Rect> {
        let Some(body) = self.request(GET_TREE) else {
            return Vec::new();
        };
        let Ok(tree) = serde_json::from_slice::<Node>(&body) else {
            return Vec::new();
        };
        tree_windows(&tree, output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_focused_workspace_floating_first() {
        let json = r#"{"id":1,"nodes":[{"id":2,"name":"DP-1","rect":{"x":0,"y":0,"width":1920,"height":1080},"focus":[10],"nodes":[
            {"id":10,"rect":{"x":0,"y":0,"width":1920,"height":1080},"nodes":[
                {"id":11,"visible":true,"rect":{"x":0,"y":0,"width":960,"height":1080},"window_rect":{"x":2,"y":2,"width":956,"height":1076}}
            ],"floating_nodes":[
                {"id":12,"visible":true,"rect":{"x":100,"y":100,"width":400,"height":300}}
            ]},
            {"id":20,"rect":{"x":0,"y":0,"width":1920,"height":1080},"nodes":[
                {"id":21,"visible":false,"rect":{"x":0,"y":0,"width":1920,"height":1080}}
            ]}
        ]}]}"#;
        let tree: Node = serde_json::from_str(json).unwrap();
        let out = OutputInfo {
            name: "DP-1".into(),
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let wins = tree_windows(&tree, &out);
        assert_eq!(
            wins,
            vec![
                Rect::new(100.0, 100.0, 400.0, 300.0),
                Rect::new(2.0, 2.0, 956.0, 1076.0)
            ]
        );
    }
}
