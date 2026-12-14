#include <map>
#include <set>
int main() {
  std::map<int, int> m = {{2, 20}, {1, 10}};
  std::set<int> s = {3, 1, 2};
  std::multimap<int, int> mm = {{1, 10}, {1, 11}, {2, 20}};
  std::multiset<int> ms = {3, 1, 1, 2};
  return m.size() + s.size() + mm.size() + ms.size();
}
