#include <string>
#include <vector>
using namespace std;
int main() {
  string s(1000, 'x');
  vector<int> v(1000, 7);
  v[999] = 42;
  s[999] = 'y';
  return 0;
}
