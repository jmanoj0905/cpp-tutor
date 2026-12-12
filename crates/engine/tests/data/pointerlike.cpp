// Task 11: contiguous iterators and smart pointers as reference cells, and a
// block-scope static of an inline function (DW_AT_external: a global).
#include <deque>
#include <memory>
#include <string>
#include <vector>
using namespace std;

inline int bump() {
  static int hits = 0;
  return ++hits;
}

int main() {
  vector<int> v = {10, 20, 30};
  auto it = v.begin() + 1;
  deque<int> dq = {4, 5, 6};
  auto dit = dq.begin() + 2;
  string s = "hey";
  auto sit = s.begin();
  unique_ptr<int> up(new int(5));
  unique_ptr<int> none;
  shared_ptr<int> sp = make_shared<int>(7);
  shared_ptr<int> sp2(new int(8));
  shared_ptr<int> sp3 = sp2;
  weak_ptr<int> wp = sp;
  int h = bump() + bump();
  return *it + *dit + *sit + *up + *sp + *sp3 + h + (int)wp.use_count();
}
