// A square grid of 0 and 1, walked breadth first.
#include <queue>
#include <vector>
using namespace std;

vector<vector<int>> nearest(vector<vector<int>> &mat) {
    int n = mat.size();
    vector<vector<bool>> visited(n, vector<bool>(n, false));
    vector<vector<int>> dist(n, vector<int>(n, 0));
    queue<pair<int, int>> q;
    for (int i = 0; i < n; i++)
        for (int j = 0; j < n; j++)
            if (mat[i][j] == 0) {
                visited[i][j] = true; // start
                q.push({i, j});
            }
    int dr[] = {0, 1, 0, -1}, dc[] = {1, 0, -1, 0};
    while (!q.empty()) {
        int r = q.front().first, c = q.front().second;
        q.pop();
        for (int d = 0; d < 4; d++) {
            int nr = r + dr[d], nc = c + dc[d];
            if (nr < 0 || nc < 0 || nr >= n || nc >= n || visited[nr][nc]) continue;
            visited[nr][nc] = true;
            dist[nr][nc] = dist[r][c] + 1; // reached
            q.push({nr, nc});
        }
    }
    return dist;
}

int main() {
    vector<vector<int>> mat = {{0, 0, 1}, {0, 1, 1}, {1, 1, 1}};
    vector<vector<int>> res = nearest(mat);
    return res[2][2]; // done
}
