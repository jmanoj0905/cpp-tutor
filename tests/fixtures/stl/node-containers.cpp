#include <list>
#include <forward_list>
#include <map>
#include <set>
#include <unordered_map>
#include <unordered_set>
using namespace std;
int main() {
  list<int> l = {1, 2, 3};
  list<int> empty;
  forward_list<int> fl = {4, 5, 6};
  map<int, int> m = {{1, 10}, {2, 20}};
  set<int> s = {7, 8, 9};
  multimap<int, int> mm = {{1, 10}, {1, 11}, {2, 20}};
  multiset<int> ms = {7, 7, 8};
  unordered_map<int, int> um = {{5, 50}, {6, 60}};
  unordered_set<int> us = {10, 11};
  unordered_multimap<int, int> umm = {{5, 50}, {5, 51}, {6, 60}};
  unordered_multiset<int> ums = {10, 10, 11};
  int done = l.size() + m.size() + um.size();
  return done;
}
