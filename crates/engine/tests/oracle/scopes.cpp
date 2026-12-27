// Everything that could fool a model kept from row to row: scopes that come
// and go around the same arrays, one name for two arrays, values that change
// and change back unseen, and numbers that are more than numbers.
#include <array>
#include <deque>
#include <map>
#include <optional>
#include <queue>
#include <set>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>
using namespace std;

enum Color { Red, Green };
enum class Wide : long long { A = 1, B = 5000000000 };
struct Bits {
  unsigned a : 3;
  unsigned b : 5;
  int whole;
};
union Both {
  int i;
  float f;
};
struct Node {
  int value;
  Node *next;
};

int table[6];
int seen_count = 0;
bool visited[5];
int grid[3][4];
unordered_map<int, int> memo;

int climb(int n) {
  if (n < 2) return 1;
  if (memo.count(n)) return memo[n];
  int left = climb(n - 1);
  int right = climb(n - 2);
  return memo[n] = left + right;
}

void shadow() {
  for (int round = 0; round < 3; round++) {
    {
      int dp[3] = {round, 2, 3};
      if (dp[0] > dp[1]) dp[2] = dp[0] + dp[1];
      dp[1] = dp[0] + dp[2];
      char word[4] = "abc";
      word[1] = 'x';
      word[1] = 'b';
    }
    {
      int pad = round;
      int dp[3] = {4, 5, 6 + pad};
      dp[1] = dp[0] + dp[2];
      dp[1] = 5;
    }
  }
}

// The outer array comes back into view as it was, in between the inner ones.
void hide() {
  int far[40] = {1, 2, 3};
  char gap[40] = "outer";
  for (int k = 0; k < 4; k++) {
    int pad[40] = {k};
    if (pad[0] > 1) {
      int far[40] = {9, 8, 7 + k};
      char gap[40] = "inner";
      far[1] = far[0] + far[2];
      gap[0] = 'I';
    }
  }
  far[1] = far[0] + gap[0];
}

void fill(int *a, int n, int v) {
  for (int i = 0; i < n; i++) a[i] = v + i;
}

// Calls that change what their callers show.
int sum(int n) {
  if (n == 0) return 0;
  int rest = sum(n - 1);
  return rest + n;
}

void put(int *to, int depth) {
  if (depth > 0) return put(to, depth - 1);
  *to = 7;
  *to += 1;
}

int *shared_to = nullptr;
int bump(int depth) {
  if (depth == 0) {
    *shared_to += 5;
    return *shared_to;
  }
  int own = bump(depth - 1);
  return own + 1;
}

int nest(int n) {
  int own[3] = {n, n + 1, n + 2};
  if (n < 70) own[1] = nest(n + 1);
  return own[1];
}

int holds(int depth) {
  vector<int> kept = {1, 2};
  int got = sum(2);
  if (depth > 0) got += holds(depth - 1);
  kept.push_back(got);
  return kept[2];
}

int block_of(int n) {
  int *made = new int[2];
  made[0] = n;
  int read = made[0];
  delete[] made;
  return read;
}

int twice(int n) {
  int out = n * 2;
  return out;
}
int half(int n) {
  int out = n / 2;
  return out;
}

void calls() {
  int mine = 1;
  mine += sum(3);
  put(&mine, 2);
  shared_to = &mine;
  mine += bump(2);
  mine += nest(0);
  mine += holds(1);
  mine += block_of(mine);
  mine += twice(mine);
  mine += half(mine);
}

int main() {
  calls();
  int local[4];
  Color colors[2] = {Red, Red};
  Wide wide[2] = {Wide::A, Wide::A};
  Bits bits{1, 2, 3};
  Both both;
  both.i = 1;
  long long big[2] = {1, 2};
  double dist[3] = {0.5, 1e300, -0.0};
  short shorts[2] = {1, -1};
  for (int i = 0; i < 4; i++) {
    int twice = i * 2;
    local[i] = twice;
    if (i % 2) {
      int inner = local[i];
      local[i] = inner + 1;
      local[i] = inner;
    }
    table[i] = local[i];
  }
  colors[1] = Green;
  wide[1] = Wide::B;
  bits.b = 7;
  bits.whole = 9;
  both.f = 2.5f;
  big[0] = 9007199254740993LL;
  dist[0] = 2147483647;
  dist[2] = 1.0 / 3;
  shorts[0] = 300;
  shadow();
  hide();
  climb(6);
  climb(7);
  fill(local, 4, 10);
  fill(table, 4, 20);
  fill(local, 4, 10);
  for (int r = 0; r < 3; r++)
    for (int c = 0; c < 4; c++) {
      grid[r][c] = r == c ? 2147483647 : r - c;
      visited[(r + c) % 5] = c % 2;
      seen_count++;
    }
  vector<int> v = {1, 2, 3}, w = {7, 8, 9};
  v[1] = 5;
  swap(v, w);
  v[1] = 6;
  v.push_back(4);
  v[1] = 8;
  v.pop_back();
  vector<vector<int>> edges = {{0, 1}, {1, 2}, {2, -1}};
  edges[2][1] = 0;
  edges[1][0] = 2;
  vector<bool> flags(5);
  flags[3] = true;
  pair<int, int> p{1, 2};
  p.second = 3;
  array<int, 3> fixed = {1, 2, 3};
  fixed[2] = 4;
  optional<int> maybe;
  maybe = 3;
  *maybe = 4;
  deque<int> d = {1, 2};
  d[0] = 9;
  d.push_front(0);
  queue<int> q(d);
  q.front() = 3;
  q.pop();
  priority_queue<int> pq;
  pq.push(3);
  pq.push(5);
  set<int> s = {3, 1};
  s.insert(2);
  map<string, int> counts;
  counts["a"]++;
  counts["b"] = counts["a"] + 1;
  counts["a"]++;
  string text = "hello";
  text[0] = 'j';
  Node b{2, nullptr};
  Node *a = new Node{1, &b};
  a->value = 7;
  a->next = new Node{3, nullptr};
  a->next->value = 8;
  int *block = new int[3];
  block[0] = 1;
  block[2] = block[0] + 1;
  delete[] block;
  block = new int[3]();
  block[1] = 4;
  delete a->next;
  a->next = nullptr;
  delete a;
  delete[] block;
  int late = v[1] + p.second;
  late++;
  return late > 0 ? 0 : 1;
}
