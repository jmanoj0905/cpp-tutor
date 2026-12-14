#include <memory>
int main() {
  std::unique_ptr<int> up(new int(7));
  int r = *up;
  return r;
}
