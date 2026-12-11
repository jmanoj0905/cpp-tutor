#include <vector>
using namespace std;
int main() {
  vector<vector<bool>> visited(4, vector<bool>(4, false));
  visited[1][2] = true;
  return 0;
}
