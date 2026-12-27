// Kahn's algorithm: edges first, then lists of neighbours.
#include <queue>
#include <vector>
using namespace std;

vector<int> sorted(vector<vector<int>> &adj) {
    int n = adj.size();
    vector<int> indegree(n, 0), res;
    for (int u = 0; u < n; u++)
        for (int v : adj[u]) indegree[v]++;
    queue<int> q;
    for (int i = 0; i < n; i++)
        if (indegree[i] == 0) q.push(i);
    while (!q.empty()) {
        int node = q.front();
        q.pop();
        res.push_back(node);
        for (int next : adj[node]) {
            indegree[next]--; // relax
            if (indegree[next] == 0) q.push(next);
        }
    }
    return res;
}

int main() {
    vector<vector<int>> edges = {{0, 1}, {0, 2}, {1, 3}, {2, 3}};
    vector<vector<int>> adj(4); // edges only
    for (auto &e : edges) adj[e[0]].push_back(e[1]);
    vector<int> order = sorted(adj);
    return order[3];
}
