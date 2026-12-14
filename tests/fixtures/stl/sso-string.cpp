#include <string>
int main() {
  std::string e;
  std::string s = "hi";
  std::string l = "this string is longer than sso";
  s += '!';
  return (int)(e.size() + s.size() + l.size());
}
