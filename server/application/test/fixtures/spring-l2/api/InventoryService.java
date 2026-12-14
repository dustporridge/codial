package shop.inventory;

@Service
public class InventoryService {
  @Autowired
  private StockMapper stock;

  public void releaseStock(long id) {
    stock.release(id);
  }
}
