package test;
@Service
public class KlineServiceImpl implements KlineService {
    private StockMapper mapper;
    public void list(String symbol) { mapper.load(); }
    public void extra() { mapper.selectOne(); }
}
