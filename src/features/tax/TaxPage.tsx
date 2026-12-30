import { useEffect, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { FeatureHeader } from '@/components/layout/FeatureHeader';
import { PageActiveContext, useIsPageActive } from '@/components/layout/PageActiveContext';
import { TutorialLink } from '@/components/common/TutorialLink';
import { SingleQueryTab } from './components/SingleQueryTab';
import { CalcTab } from './components/CalcTab';
import { BatchQueryTab } from './components/BatchQueryTab';
import { UpdateTab } from './components/UpdateTab';
import { DataStatsTab } from './components/DataStatsTab';

const validTabs = ['single', 'calc', 'batch', 'update', 'stats'];
export function TaxPage() {
  const [params, setParams] = useSearchParams();
  const isActive = useIsPageActive();
  const [tab, setTab] = useState(() => {
    const requested = params.get('tab') || 'single';
    return validTabs.includes(requested) ? requested : 'single';
  });

  // 仅在本页可见且 URL 显式带合法 ?tab= 时同步，防止其他页面的查询参数重置本页页签
  useEffect(() => {
    if (!isActive) return;
    const requested = params.get('tab');
    if (requested && validTabs.includes(requested)) {
      setTab(requested);
    }
  }, [isActive, params]);

  const handleTabChange = (value: string) => {
    setTab(value);
    setParams(value === 'single' ? {} : { tab: value });
  };

  return (
    <div className="lt-feature space-y-6">
      <FeatureHeader eyebrow="TRADE / TARIFF" title="英国 / 北爱尔兰关税查询"
        description="输入商品编码，查询中国原产商品进入英国与北爱尔兰的普通第三国税率；暂无数据时显示 —。"
        illustrationSrc="/illustrations/tariff-hero.svg"
        action={<TutorialLink featureId="tax" variant="outline" />}/>
      <Tabs value={tab} onValueChange={handleTabChange} className="space-y-4">
        <TabsList>
          <TabsTrigger value="single">单码查询</TabsTrigger>
          <TabsTrigger value="calc">成本试算</TabsTrigger>
          <TabsTrigger value="batch">批量查询</TabsTrigger>
          <TabsTrigger value="update">数据更新与审核</TabsTrigger>
          <TabsTrigger value="stats">数据统计</TabsTrigger>
        </TabsList>
        <TabsContent value="single" forceMount className="space-y-4 data-[state=inactive]:hidden">
          <PageActiveContext.Provider value={isActive && tab === 'single'}>
            <SingleQueryTab />
          </PageActiveContext.Provider>
        </TabsContent>
        <TabsContent value="calc" forceMount className="space-y-4 data-[state=inactive]:hidden">
          <PageActiveContext.Provider value={isActive && tab === 'calc'}>
            <CalcTab />
          </PageActiveContext.Provider>
        </TabsContent>
        <TabsContent value="batch" forceMount className="space-y-4 data-[state=inactive]:hidden">
          <PageActiveContext.Provider value={isActive && tab === 'batch'}>
            <BatchQueryTab />
          </PageActiveContext.Provider>
        </TabsContent>
        <TabsContent value="update" className="space-y-4"><UpdateTab /></TabsContent>
        <TabsContent value="stats" className="space-y-4"><DataStatsTab /></TabsContent>
      </Tabs>
    </div>
  );
}
