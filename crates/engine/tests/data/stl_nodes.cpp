#include <forward_list>
#include <list>
#include <map>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>
using namespace std;

int total(map<int, int> m) {
  int t = 0;
  for (auto &kv : m) t += kv.second;
  return t;
}

int main() {
  list<int> big;
  for (int i = 0; i < 140; i++) big.push_back(i);
  forward_list<int> fl = {4, 5, 6};
  map<int, int> m = {{2, 20}, {1, 10}, {3, 30}};
  multiset<int> ms = {3, 1, 1};
  unordered_map<int, int> um;
  for (int i = 0; i < 40; i++) um[i] = i * i;
  map<string, int> words = {{"a long key that is not short", 1}, {"b", 2}};
  map<int, vector<int>> mv = {{1, {7, 8}}, {2, {9}}};
  vector<set<int>> vs(2);
  vs[0].insert(5);
  int t = total(m);
  return t + (int)(big.size() + um.size() + words.size() + mv.size() + vs.size());
}
