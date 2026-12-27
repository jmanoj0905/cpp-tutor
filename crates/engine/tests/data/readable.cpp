#include <iostream>
#include <map>
#include <queue>
#include <set>
#include <string>
#include <utility>
#include <vector>
using namespace std;

char pile[20];
int top = -1;

void push(char c) {
  pile[++top] = c; // push
}

string join(const vector<int> &parts, string sep, int n) {
  if (n == 0)
    return ""; // empty
  string rest = join(parts, sep, n - 1);
  return rest + sep + to_string(parts[n - 1]); // joined
}

int main() {
  push('a');
  push('b');
  int depth = top; // pushed

  set<int> seen = {10, 30};
  seen.insert(20);
  int size = seen.size(); // inserted

  map<string, int> ages = {{"ann", 1}, {"cat", 3}};
  ages["bob"] = 2;
  size = ages.size(); // mapped
  ages["cat"] = 4;
  size = ages.size(); // aged

  priority_queue<pair<int, int>, vector<pair<int, int>>, greater<pair<int, int>>> heap;
  heap.push({5, 1});
  heap.push({7, 2});
  heap.push({3, 3});
  size = heap.size(); // heaped

  string word = "high";
  word = "hill";
  size = word.size(); // replaced
  word[0] = 'b';
  size = word.size(); // lettered

  pair<int, string> node = {4, "x"};
  auto [mask, name] = node;
  size = mask; // bound
  auto &[key, label] = node;
  key = 9;
  size = key; // tied
  for (auto &[who, age] : ages)
    size += age; // looped

  vector<int> parts = {1, 2};
  string text = join(parts, "-", 2);
  cout << text << size << depth << name << label << "\n"; // done
}
