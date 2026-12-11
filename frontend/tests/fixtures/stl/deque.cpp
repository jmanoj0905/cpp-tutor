#include <deque>
int main() {
  std::deque<int> d;
  d.push_back(1); d.push_back(2); d.push_front(0);
  return d.size();
}
