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
