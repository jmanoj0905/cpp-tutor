#include <climits>
#include <iostream>
#include <queue>
#include <vector>
using namespace std;

// The shortest distance from start to every node.
vector<int> dijkstra(const vector<vector<pair<int, int>>>& graph, int start) {
    vector<int> dist(graph.size(), INT_MAX);
    priority_queue<pair<int, int>, vector<pair<int, int>>, greater<pair<int, int>>> pq;
    dist[start] = 0;
    pq.push({0, start});
    while (!pq.empty()) {
        auto [d, node] = pq.top();
        pq.pop();
        if (d > dist[node]) {
            continue;  // a shorter way was found meanwhile
        }
        for (const auto& [next, weight] : graph[node]) {
            int through = d + weight;
            if (through < dist[next]) {
                dist[next] = through;
                pq.push({through, next});
            }
        }
    }
    return dist;
}

int main() {
    // graph[node] holds {neighbour, weight} pairs.
    vector<vector<pair<int, int>>> graph(5);
    graph[0] = {{1, 4}, {2, 1}};
    graph[1] = {{3, 1}};
    graph[2] = {{1, 2}, {3, 5}};
    graph[3] = {{4, 3}};

    vector<int> dist = dijkstra(graph, 0);
    for (int node = 0; node < (int)dist.size(); node++) {
        cout << "0 to " << node << ": " << dist[node] << endl;
    }
    return 0;
}
