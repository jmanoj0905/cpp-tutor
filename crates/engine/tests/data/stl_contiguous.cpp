#include <array>
#include <bitset>
#include <deque>
#include <queue>
#include <stack>
#include <string>
#include <tuple>
#include <utility>
#include <vector>
using namespace std;

int total(vector<int> xs) {
  int s = 0;
  for (int x : xs) s += x;
  return s;
}

int main() {
  vector<int> v;
  v.push_back(10);
  v.push_back(20);
  v.push_back(30);
  int *p = &v[1];
  vector<pair<int, int>> prs = {{1, 2}, {3, 4}};
  vector<vector<pair<int, int>>> adj = {{{5, 6}}, {}};
  string sso = "hi";
  string longs = "a string longer than fifteen";
  bitset<8> bs(5);
  array<int, 3> arr = {7, 8, 9};
  tuple<int, int, int> tp = make_tuple(1, 2, 3);
  deque<int> dq;
  dq.push_back(1);
  dq.push_front(0);
  stack<int> st;
  st.push(4);
  queue<int> q;
  q.push(5);
  priority_queue<int, vector<int>, greater<int>> pq;
  pq.push(3);
  pq.push(1);
  vector<bool> bits(3, true);
  int t = total(v);
  return t + *p;
}
