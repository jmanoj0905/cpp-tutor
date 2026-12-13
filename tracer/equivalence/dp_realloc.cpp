// A small dynamic-programming table that grows past its initial capacity.
#include <vector>

int main() {
  std::vector<int> dp;
  dp.reserve(1);
  dp.push_back(0);
  for (int i = 1; i <= 8; i++) {
    dp.push_back(0);
    dp[i] = dp[i - 1] + i;
  }
  return dp[8] == 36 ? 0 : 1;
}
