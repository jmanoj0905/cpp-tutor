#include <string>
#include <array>
int main() {
  std::string s = "hello world";   // long enough to defeat SSO
  std::array<int, 3> a = {7, 8, 9};
  return (int)s.size() + a[0];
}
