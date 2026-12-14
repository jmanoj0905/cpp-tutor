#include <utility>
int main() {
  auto [a, b] = std::pair<int, int>(4, 5);
  int s = a + b;
  return s;
}
