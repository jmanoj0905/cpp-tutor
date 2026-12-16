#include <iostream>
#include "local.h"
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#ifndef X
#endif
using namespace std;
namespace ns { int v = 1; }
template <typename T, class U>
struct Node : public Base {
  static constexpr int k = 0x1F;
  const char* name = "a\tb\"c";
  char c = '\n';
  bool f = true, g = false;
  Node* next = nullptr;
  void* p = NULL;
  unsigned long long big = 10ULL;
  double d = 1.5e-3, e = .5f;
  virtual ~Node() override {}
private:
  mutable int m;
};
enum class Color { Red, Green };
typedef std::vector<int> Vec;
/* block
   comment */
int main(int argc, char** argv) {
  std::vector<std::pair<int, std::string>> v;
  std::map<int, int>::iterator it;
  auto x = sizeof(int) + alignof(long);
  int* q = new int[3]; delete[] q;
  for (size_t i = 0; i < 3; ++i) { if (i) continue; else break; }
  while (false) {} do {} while (0);
  switch (x) { case 1: break; default: return 1; }
  try { throw 1; } catch (...) {}
  std::cout << R"(raw)" << u8"s" << L'w' << std::endl; // trailing
  this->m = static_cast<int>(3.0);
  goto end;
end:
  return 0;
}
