use engine::analysis::graph::detect::*;
fn matrix(rows: &[&[i32]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| r.iter().map(ToString::to_string).collect())
        .collect()
}
#[test]
fn adjacency_distinguishes_square_lists_from_weights() {
    assert!(is_adjacency_matrix(&matrix(&[&[0, 1], &[1, 0]])));
    assert!(is_adjacency_matrix(&matrix(&[&[0, 8], &[8, 0]])));
    assert!(!is_adjacency_matrix(&matrix(&[
        &[1, 2, 0],
        &[0, 1, 2],
        &[0, 1, 2]
    ])));
    assert!(!is_adjacency_matrix(&matrix(&[&[1, 2], &[]])));
    assert!(!is_adjacency_matrix(&[]));
}
#[test]
fn graph_code_ignores_comments_and_strings() {
    assert!(has_graph_code("int adjacencyList[4];"));
    assert!(has_graph_code("void dfs(){ bool visited[4]; }"));
    assert!(!has_graph_code("// adjacency\n const char* s=\"graph\";"));
}
#[test]
#[ignore = "requires a recording"]
fn graphs_keep_visited_order_and_distances_when_seeking_back() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    use engine::analysis::graph::{graph_at, GraphKind};
    let rec = runner::record_compat(
        include_str!("../../../tests/fixtures/graph/dijkstra.cpp"),
        runner::Lang::Cpp,
        "",
    )
    .unwrap();
    let s = engine::Session::open(&rec).unwrap();
    let g = graph_at(&s, 60).unwrap();
    assert_eq!(g.kind, GraphKind::Matrix);
    assert_eq!(g.nodes.len(), 3);
    assert_eq!(g.edges.len(), 3);
    assert!(g.edges.iter().all(|e| e.weight.is_some()));
    assert_eq!(g.dist.len(), 3);
    // `dist` is built in place where `main` keeps its result, and the
    // recording knows the list by that name where `dist` has no place of its
    // own yet, as the memory view does.
    let name = match s.trace().arch() {
        tracelog::Arch::Amd64 => "dist",
        tracelog::Arch::Arm64 => "res",
    };
    assert_eq!(g.dist_name.as_deref(), Some(name));
    assert!(graph_at(&s, 0).is_none());
    assert_eq!(graph_at(&s, 60).unwrap(), g);
}

#[test]
fn graph_vocabulary_and_traversal_signals_disambiguate_dp_tables() {
    for source in [
        "vector<vector<int>> adj(n);",
        "vector<vector<int>> graph(n);",
        "vector<vector<int>> edges;",
        "vector<int> indegree(n, 0);",
        "vector<vector<int>> adjMatrix(v);",
        "vector<vector<int>> adj_list(v);",
        "for (int nextNeighbour : g[u]) {}",
        "queue<pair<int,int>> q; vector<vector<bool>> visited;",
        "void dfs(int r, int c, vector<vector<bool>> &visited) {}",
        "vector<vector<char>> grid; queue<pair<int,int>> q;",
    ] {
        assert!(has_graph_code(source), "{source}");
    }
    for source in [
        include_str!("../../../tests/fixtures/dp/lcs-2d.cpp"),
        "priority_queue<int, vector<int>, greater<int>> pq;",
        "int dfs(int i, vector<int> &memo) { return memo[i]; }",
        "vector<vector<int>> grid; vector<vector<int>> dp;",
        "// build the graph\ncout << \"visited node\";",
    ] {
        assert!(!has_graph_code(source), "{source}");
    }
}
