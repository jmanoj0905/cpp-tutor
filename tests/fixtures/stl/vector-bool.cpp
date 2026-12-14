#include <vector>
using namespace std;
int main() {
  vector<bool> test(10, false);
  test[3] = true;
  vector<bool> big(70, true);
  big[65] = false;
  vector<bool> empty_v;
  return 0;
}
