#include <vector>
int main() {
  std::vector<int> v = {10, 20, 30};
  auto it = v.begin() + 2;
  int* p = &v[1];
  return *it + *p;
}
