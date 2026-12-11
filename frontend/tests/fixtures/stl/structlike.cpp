#include <utility>
#include <tuple>
#include <bitset>
int main() {
  std::pair<int, int> pr = {3, 4};
  std::tuple<int, int, int> tp = std::make_tuple(1, 2, 3);
  std::bitset<8> bs(5);   // 0000 0101
  return pr.first + (int)bs.count();
}
