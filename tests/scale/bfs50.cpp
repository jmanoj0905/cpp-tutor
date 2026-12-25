#include <cstdio>

// Breadth-first search across a 50x50 grid with walls.
const int N = 50;
int wall[N][N];
int dist[N][N];
int queue[N * N];

int main() {
  for (int r = 0; r < N; r++) {
    for (int c = 0; c < N; c++) {
      dist[r][c] = -1;
      // Every fourth row is a wall with one gap, alternating sides.
      if (r % 4 == 2 && c != (r % 8 == 2 ? N - 1 : 0)) {
        wall[r][c] = 1;
      }
    }
  }
  int dr[4] = {1, 0, -1, 0};
  int dc[4] = {0, 1, 0, -1};
  int head = 0;
  int tail = 0;
  queue[tail++] = 0;
  dist[0][0] = 0;
  while (head < tail) {
    int cur = queue[head++];
    int r = cur / N;
    int c = cur % N;
    for (int d = 0; d < 4; d++) {
      int nr = r + dr[d];
      int nc = c + dc[d];
      if (nr < 0 || nc < 0 || nr >= N || nc >= N) {
        continue;
      }
      if (wall[nr][nc] || dist[nr][nc] != -1) {
        continue;
      }
      dist[nr][nc] = dist[r][c] + 1;
      queue[tail++] = nr * N + nc;
    }
  }
  printf("%d %d\n", dist[N - 1][N - 1], tail);
}
