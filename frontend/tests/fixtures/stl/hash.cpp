#include <unordered_map>
#include <unordered_set>
int main() {
  std::unordered_map<int, int> um = {{1, 100}, {2, 200}};
  std::unordered_set<int> us = {7, 8};
  std::unordered_multimap<int, int> umm = {{1, 100}, {1, 101}, {2, 200}};
  std::unordered_multiset<int> ums = {7, 7, 8};
  return um.size() + us.size() + umm.size() + ums.size();
}
