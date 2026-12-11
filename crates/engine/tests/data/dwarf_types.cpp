// DWARF model fixture: a plain struct, a union, a derived struct, STL types
// a by-value class parameter (passed by hidden reference) and a block-scope
// static (GCC wraps it in a lexical block with no address range).
#include <string>
#include <vector>

struct Point { char tag; int x; double y; };
union Num { int i; float f; char c[4]; };
struct Base { int id; };
struct Derived : Base { double w; Num n; };

int total(std::vector<int> v) {
  int t = 0;
  for (int x : v) t += x;
  return t;
}

int main() {
  std::vector<int> v{1, 2, 3};
  std::string s = "hi";
  Point p{'a', 2, 3.5};
  Num u;
  u.i = 7;
  Derived d;
  d.id = 1;
  d.w = 2.0;
  d.n.f = 1.5f;
  int t = total(v);
  {
    static int seen = 4;  // no code in the block, so no range
  }
  return t + (int)s.size() + p.x + u.i + d.id > 0 ? 0 : 1;
}
